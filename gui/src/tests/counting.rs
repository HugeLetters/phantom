//! Counts the work of each screen and action instead of timing it (#1433). Not a check: run by hand, see
//! `design-pass-desk/perf-count/README.md` in the main checkout. Each frame a window would draw is one line of numbers
//! that don't depend on how busy the machine is: processor instructions (by Rune's stage, each without what's nested in
//! it), views built, elements laid out, texts shaped, allocations, and what the graphics chip is handed.
//!
//! `COUNT_LOOK` (`phantom`, `thieves`), `COUNT_N` (torrents), `COUNT_ONLY` (parts of names, by commas), `COUNT_GPU=1` to
//! draw into textures too, `COUNT_OUT` (a file the lines are added to).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use proto::{AbsolutePath, Priority, Setting, Settings, Status, TorrentCommand, TorrentId};
use rune::{Env, FrameStage, Key, KeyEvent, PointerButton, Runtime, StageBoundary, Waker};
use rune_host::render::{Gpu, Renderer};

use super::shaded::shaded;
use crate::model::Phantom;
use crate::model::opening::{Item, OpenMany, What};
use crate::model::settings::{SettingsWindow, Tab};
use crate::platform::Show;
use crate::service::{AddError, AddRequest, Done, Incoming, MemoryService, Service};
use crate::style::setting::{Value, Values};
use crate::style::theme::Appearance;
use crate::style::thieves::{POWER_SAVING, THIEVES};
use crate::style::{Style as _, ThemeHalf};
use crate::ui::Locals;
use crate::{model, scenes};
use client::Failure;

#[global_allocator]
static ALLOCATOR: procwatch::alloc::Counting = procwatch::alloc::Counting::system();

const DT: f64 = 1.0 / 60.0;
const SIZE: (f32, f32) = (960.0, 1067.0);

/// Instructions this thread has run.
#[cfg(target_os = "macos")]
fn instructions() -> u64 {
    counters()[0]
}
/// And the cycles they took, which do hang on the machine: only to tell what a count is worth in time.
#[cfg(target_os = "macos")]
fn counters() -> [u64; 2] {
    unsafe extern "C" {
        fn thread_selfcounts(kind: i32, to: *mut u64, size: usize) -> i32;
    }
    let mut counts = [0u64; 2];
    // SAFETY: kind 1 writes two u64: instructions, cycles.
    let r = unsafe { thread_selfcounts(1, counts.as_mut_ptr(), size_of_val(&counts)) };
    assert_eq!(r, 0, "no counters");
    counts
}

thread_local! {
    /// What the fake service's own work took since it was last asked: a real one runs in another process.
    static FAKE: Cell<u64> = const { Cell::new(0) };
    static STAGES: RefCell<Stages> = RefCell::new(Stages::default());
}

/// Instructions by stage, each without the stages inside it.
#[derive(Default)]
struct Stages {
    open: Vec<(FrameStage, u64, u64)>,
    own: BTreeMap<String, u64>,
}

impl Stages {
    fn event(&mut self, stage: FrameStage, boundary: StageBoundary) {
        let now = instructions();
        match boundary {
            StageBoundary::Begin => self.open.push((stage, now, 0)),
            StageBoundary::End => {
                let Some((begun, at, inside)) = self.open.pop() else { return };
                let all = now - at;
                *self.own.entry(format!("{begun:?}")).or_default() += all.saturating_sub(inside);
                if let Some(outer) = self.open.last_mut() {
                    outer.2 += all;
                }
            }
        }
    }
}

/// A service whose own work is told apart, at the real engine's pace: it looks at its torrents twice a second, where the
/// fake sends ten changes. `quiet`: nothing changes but what the app asks for.
struct Metered {
    fake: MemoryService,
    quiet: bool,
    /// When it last looked, and how many more polls in a row it answers, after a command.
    looked: Option<f64>,
    now: f64,
    owes: u8,
}

/// The engine's (`service/src/engine/mod.rs`).
const POLL_EVERY: f64 = 0.5;

impl Metered {
    fn new(fake: MemoryService, quiet: bool) -> Self {
        Self { fake, quiet, looked: None, now: 0.0, owes: 30 }
    }

    fn asked(&mut self) -> &mut MemoryService {
        self.owes = 3;
        &mut self.fake
    }
}

fn metered<T>(run: impl FnOnce() -> T) -> T {
    let at = instructions();
    let out = run();
    FAKE.set(FAKE.get() + instructions() - at);
    out
}

impl Service for Metered {
    fn add(&mut self, sources: Vec<AddRequest>, destination: Option<AbsolutePath>, done: Done<Vec<Result<proto::Added, AddError>>>) {
        self.asked().add(sources, destination, done)
    }
    fn command(&mut self, ids: &[TorrentId], command: TorrentCommand, done: Done<Vec<(TorrentId, Failure)>>) {
        self.asked().command(ids, command, done)
    }
    fn moves(&mut self, to: AbsolutePath, moves: Vec<proto::MoveOf>, done: Done<Vec<(TorrentId, Failure)>>) {
        self.asked().moves(to, moves, done)
    }
    fn clashes(
        &mut self,
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        names: BTreeMap<TorrentId, proto::FileName>,
        done: Done<Result<Vec<proto::Clashing>, Failure>>,
    ) {
        self.asked().clashes(ids, to, names, done)
    }
    fn free_name(&mut self, id: TorrentId, to: AbsolutePath, done: Done<Result<proto::FileName, Failure>>) {
        self.asked().free_name(id, to, done)
    }
    fn folders(&mut self, id: TorrentId, done: Done<Result<Vec<proto::FolderOnDisk>, Failure>>) {
        self.asked().folders(id, done)
    }
    fn stream(&mut self, id: TorrentId, file: usize, done: Done<Result<Option<proto::StreamUrl>, Failure>>) {
        self.asked().stream(id, file, done)
    }
    fn undo(&mut self, done: Done<Result<proto::Undone, Failure>>) {
        self.asked().undo(done)
    }
    fn settings(&mut self, done: Done<Result<Settings, Failure>>) {
        self.asked().settings(done)
    }
    fn set_setting(&mut self, setting: Setting, by: Option<u64>, done: Done<Result<proto::SettingSet, Failure>>) {
        self.asked().set_setting(setting, by, done)
    }
    fn undo_setting(&mut self, done: Done<Result<proto::SettingUndone, Failure>>) {
        self.asked().undo_setting(done)
    }
    fn watch_details(&mut self, ids: Vec<TorrentId>) {
        self.asked().watch_details(ids)
    }
    fn retry(&mut self) {
        self.asked().retry()
    }
    fn poll(&mut self, now: f64) -> Vec<Incoming> {
        self.now = now;
        let due = !self.quiet && self.looked.is_none_or(|at| now - at >= POLL_EVERY - 1e-6);
        if !due && self.owes == 0 {
            return vec![];
        }
        self.owes = self.owes.saturating_sub(1);
        if due {
            self.looked = Some(now);
        }
        metered(|| self.fake.poll(now))
    }
    fn next_wake(&self) -> Option<Duration> {
        if self.owes > 0 {
            return Some(Duration::ZERO);
        }
        (!self.quiet).then(|| Duration::from_secs_f64((self.looked.unwrap_or(0.0) + POLL_EVERY - self.now).max(0.0)))
    }
}

/// Draws a frame as Rune's window does, into textures. Always whole: past 8 MiB Rune keeps no last frame on an Apple
/// chip, and this window's is 31.
struct Screen {
    gpu: Rc<Gpu>,
    renderer: Renderer,
    views: Vec<rune_gpu::TextureView>,
    px: (u32, u32),
    seq: usize,
}

const FORMAT: rune_gpu::TextureFormat = rune_gpu::TextureFormat::Rgba16Float;

impl Screen {
    fn new(gpu: Rc<Gpu>, size: (f32, f32)) -> Self {
        let px = ((size.0 * 2.0) as u32, (size.1 * 2.0) as u32);
        let mut renderer = Renderer::new(&gpu.device, FORMAT);
        renderer.attach_gpu(&gpu);
        let views = (0..3)
            .map(|_| {
                gpu.device
                    .create_texture(&rune_gpu::TextureDescriptor {
                        label: Some("window"),
                        size: rune_gpu::Extent3d { width: px.0, height: px.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: rune_gpu::TextureDimension::D2,
                        format: FORMAT,
                        usage: rune_gpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .collect();
        Self { gpu, renderer, views, px, seq: 0 }
    }

    /// Instructions to prepare and encode it, draw calls, passes.
    fn draw<S: 'static>(&mut self, rt: &mut Runtime<S>) -> [u64; 4] {
        let at = instructions();
        let core = rt.core_mut();
        self.renderer.reset_frame_draw_stats();
        let clear = core.clear_color_for([self.px.0 as f32, self.px.1 as f32]);
        rune_host::frame::host_step::prepare_gpu_resources(&mut self.renderer, &self.gpu, core, self.px, false);
        let prepared = instructions();
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.seq += 1;
        let view = &self.views[self.seq % 3];
        rune_host::frame::host_step::draw_ui(&mut self.renderer, &self.gpu, &mut encoder, view, core, self.px, clear);
        self.gpu.queue.submit([encoder.finish()]);
        let done = instructions();
        let stats = self.renderer.take_frame_draw_stats();
        // One frame at a time, so the chip has nothing waiting.
        self.gpu.device.poll(rune_gpu::PollType::wait_indefinitely()).ok();
        [prepared - at, done - prepared, stats.draw_calls.into(), stats.render_passes.into()]
    }
}

/// A window that draws a frame only when something asks for one, as Rune's host does.
struct Counted<S: 'static> {
    rt: Runtime<S>,
    woken: Arc<AtomicBool>,
    animating: bool,
    screen: Option<Screen>,
    observed: rune_host::frame::stage::HostObservability,
    views: fn(&S) -> u64,
    size: (f32, f32),
    head: String,
    out: Vec<String>,
    /// Instructions of the input since the last frame.
    input: u64,
}

impl<S: 'static> Counted<S> {
    fn new(
        mut rt: Runtime<S>,
        size: (f32, f32),
        locals: fn(&S) -> &Locals,
        views: fn(&S) -> u64,
        gpu: Option<Rc<Gpu>>,
        head: String,
    ) -> Self {
        let woken = Arc::new(AtomicBool::new(false));
        let wakes = woken.clone();
        let wake: Waker = Arc::new(move || wakes.store(true, Ordering::Relaxed));
        locals(&rt.state).wake_with(wake);
        rt.window_focus(true);
        let hook = rune_host::frame::stage::WindowObservability {
            on_frame_stage: Some(rune_host::frame::stage::StageRegistration {
                gate: None,
                hook: Box::new(|e| STAGES.with_borrow_mut(|s| s.event(e.stage(), e.boundary()))),
            }),
            ..Default::default()
        };
        let observed = rune_host::frame::stage::new_host_observability(hook, None);
        let screen = gpu.map(|gpu| Screen::new(gpu, size));
        let mut w = Self { rt, woken, animating: true, screen, observed, views, size, head, out: vec![], input: 0 };
        // Everything lands, and what's drawn for the first time has been.
        w.pass("", 3.0);
        w
    }

    /// Something the person does: its own work goes to the next frame.
    fn does(&mut self, run: impl FnOnce(&mut Runtime<S>)) {
        let at = instructions();
        run(&mut self.rt);
        self.input += instructions() - at;
        self.woken.store(true, Ordering::Relaxed);
    }

    /// `secs` go by at 60 frames a second, a frame drawn for each that something asks for.
    fn pass(&mut self, action: &str, secs: f64) {
        self.frames(action, (secs / DT).round() as u32, |_, _| {});
    }

    /// `ticks` refreshes, `each` run before each.
    fn frames(&mut self, action: &str, ticks: u32, mut each: impl FnMut(&mut Self, u32)) {
        let mut since = 0.0;
        for tick in 0..ticks {
            each(self, tick);
            since += DT;
            let ready = self.woken.swap(false, Ordering::Relaxed)
                || self.animating
                || self.rt.has_pending_input()
                || self.rt.live_pending()
                || self.rt.next_wake().is_some_and(|w| w.as_secs_f64() <= since + DT * 0.25);
            if !ready {
                continue;
            }
            self.frame(action, tick, since);
            since = 0.0;
        }
    }

    fn frame(&mut self, action: &str, tick: u32, dt: f64) {
        let stats = self.rt.core_mut().stats;
        {
            let stats = &mut self.rt.core_mut().stats;
            (stats.layout_nodes, stats.layout_solver_visits, stats.layout_placed_nodes) = (0, 0, 0);
        }
        let views = (self.views)(&self.rt.state);
        let fell = self.rt.retained_stats().fallbacks;
        FAKE.set(0);
        STAGES.with_borrow_mut(|s| *s = Stages::default());
        let (allocs, bytes) = (procwatch::alloc::thread_allocations(), procwatch::alloc::thread_allocated_bytes().unwrap_or(0));
        let scope = self.observed.scope_stages(None);
        let [at, cycles] = counters();
        self.animating = self.rt.frame(dt);
        let step = (instructions() - at).saturating_sub(FAKE.get());
        drop(scope);
        let (allocs, bytes) =
            (procwatch::alloc::thread_allocations() - allocs, procwatch::alloc::thread_allocated_bytes().unwrap_or(0) - bytes);
        let after = self.rt.core_mut().stats;
        let views = (self.views)(&self.rt.state) - views;
        let gpu = self.screen.as_mut().map_or([0; 4], |s| s.draw(&mut self.rt));
        let cycles = counters()[1] - cycles;
        let input = std::mem::take(&mut self.input);
        if action.is_empty() {
            return;
        }
        let (windows, things) = shaded(&self.rt, self.size);
        let own = STAGES.with_borrow_mut(|s| std::mem::take(&mut s.own));
        let mut own: String = own.iter().map(|(k, v)| format!(",\"{k}\":{v}")).collect();
        // Why Rune built the whole view for what asked only for its own part.
        let regions = self.rt.retained_stats();
        if regions.fallbacks > fell {
            own += &format!(",\"fell\":\"{:?}\"", regions.last_fallback);
        }
        self.out.push(format!(
            "{{{},\"do\":\"{action}\",\"tick\":{tick},\"cycles\":{cycles},\"input\":{input},\"step\":{step},\"fake\":{},\"prep\":{},\"encode\":{},\"views\":{views},\"rebuilds\":{},\"relayouts\":{},\"remounts\":{},\"laid\":{},\"visits\":{},\"shaped\":{},\"allocs\":{allocs},\"bytes\":{bytes},\"windows\":{windows:.3},\"things\":{things},\"draws\":{},\"passes\":{}{own}}}",
            self.head,
            FAKE.get(),
            gpu[0],
            gpu[1],
            after.rebuilds - stats.rebuilds,
            after.relayouts - stats.relayouts,
            after.remounts - stats.remounts,
            after.layout_nodes,
            after.layout_solver_visits,
            after.shaped,
            gpu[2],
            gpu[3],
        ));
    }

    /// The middle of the element whose path ends with `key`.
    fn middle(&self, key: &str) -> (f32, f32) {
        let suffix = format!("/{key}");
        let e = self.rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&suffix));
        let [x, y, w, h] = e.unwrap_or_else(|| panic!("no {key:?}")).rect;
        (x + w / 2.0, y + h / 2.0)
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.does(|rt| {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        });
    }

    fn key(&mut self, key: Key) {
        self.does(|rt| rt.key(KeyEvent { key, mods: Default::default() }));
    }

    fn done(self) {
        let Some(path) = std::env::var_os("COUNT_OUT") else {
            return self.out.iter().for_each(|l| println!("{l}"));
        };
        let mut file = std::fs::File::options().create(true).append(true).open(path).expect("COUNT_OUT");
        self.out.iter().for_each(|l| writeln!(file, "{l}").expect("written"));
    }
}

fn style_on(looks: &mut crate::style::theme::Looks, thieves: bool) {
    style_saving(looks, thieves, "never")
}

fn style_saving(looks: &mut crate::style::theme::Looks, thieves: bool, saving: &'static str) {
    if !thieves {
        return;
    }
    let mut settings = Values::defaults(THIEVES.settings());
    assert!(settings.set(POWER_SAVING, Value::Choice(saving)));
    for half in Appearance::BOTH {
        looks.set(half, ThemeHalf { style: &THIEVES, settings: settings.clone() });
    }
}

/// `n` torrents: a third downloading, the rest seeding, one of ten paused; the numbers of those in motion change each
/// time the service looks. `short`: they don't all fit on the disk, so some warn, each with a star that turns.
fn torrents(n: u64, short: bool) -> MemoryService {
    let mib = 1 << 20;
    let size = if short { 90_000 } else { 1_000 };
    let one = |i: u64| {
        let (status, got) = match i % 10 {
            0 | 3 | 6 => (Status::Downloading, 200 * mib),
            9 => (Status::Paused, 300 * mib),
            _ => (Status::Seeding, size * mib),
        };
        let down = if status == Status::Downloading { 5 * mib } else { 0 };
        scenes::t(i, &format!("Season 1, Episode {i} [1080p]"), status, got, size * mib, down, mib, 12)
    };
    let file = |index: usize| proto::File {
        original: None,
        index,
        path: format!("Extras/File {index}.mkv").into(),
        size_bytes: 7_000 * mib,
        progress_bytes: Some(7_000 * mib),
        priority: Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: true,
        too_big: None,
    };
    let files = (0..12).map(file).collect();
    MemoryService::new().with_torrents((0..n).map(one).collect()).with_files(1, files)
}

/// One more, downloading among those that stand.
fn one_moving() -> proto::TorrentInfo {
    let mib = 1 << 20;
    scenes::t(5_000, "Season 1, Episode 2 [1080p]", Status::Downloading, 200 * mib, 1_000 * mib, 5 * mib, mib, 12)
}

struct Plan {
    thieves: bool,
    n: u64,
    gpu: Option<Rc<Gpu>>,
}

impl Plan {
    fn head(&self) -> String {
        format!("\"look\":\"{}\",\"n\":{}", if self.thieves { "thieves" } else { "phantom" }, self.n)
    }

    /// The main window; `setup` runs before its first frame.
    fn main(&self, quiet: bool, setup: impl FnOnce(&mut Phantom)) -> Counted<Phantom> {
        self.with(torrents(self.n, false), quiet, setup)
    }

    fn with(&self, service: MemoryService, quiet: bool, setup: impl FnOnce(&mut Phantom)) -> Counted<Phantom> {
        let app = crate::platform::band::os().install(crate::wide(rune::App::new(crate::spec())), crate::style::Spacing::phantom().toolbar);
        let mut rt = app.headless_runtime(SIZE, Env { system_dark: true, scale: 2.0 });
        rt.state.service = Box::new(Metered::new(service, quiet));
        style_on(&mut rt.state.looks.borrow_mut(), self.thieves);
        setup(&mut rt.state);
        Counted::new(rt, SIZE, |s| &s.screen.locals, |s| s.screen.locals.views(), self.gpu.clone(), self.head())
    }

    fn settings(&self, scene: &str) -> Counted<SettingsWindow> {
        let app = crate::wide(rune::App::new(crate::settings_spec()));
        let mut rt = app.headless_runtime(crate::SETTINGS_SIZE, Env { system_dark: true, scale: 2.0 });
        (scenes::SETTINGS.iter().find(|(name, _)| *name == scene).expect("a scene").1)(&mut rt.state);
        style_on(&mut rt.state.looks.borrow_mut(), self.thieves);
        Counted::new(rt, crate::SETTINGS_SIZE, |s| &s.locals, |s| s.locals.views(), self.gpu.clone(), self.head())
    }
}

/// How long a motion is watched: longer for a sampling profiler to look at.
fn secs(or: f64) -> f64 {
    std::env::var("COUNT_SECS").map_or(or, |s| s.parse().expect("seconds"))
}

/// What the person leaves on screen, `motions` going and nothing else: `stars`; `bars`, or `onebar`; `chosen`, a row
/// with its sliver, and the details pane; `live`, the numbers changing; `short`, torrents short of disk space;
/// `saving`, the look saving power.
fn at_rest(plan: &Plan, motions: &str) {
    let has = |motion: &str| motions.split('+').any(|m| m == motion);
    let service = torrents(plan.n, has("short"));
    // A paused torrent's bar doesn't move.
    let service = if has("bars") || has("live") || has("short") { service } else { service.paused() };
    let service = if has("onebar") { service.with_torrents(vec![one_moving()]) } else { service };
    let mut w = plan.with(service, !has("live"), |s| {
        if has("chosen") {
            s.table.select("1");
        }
        if has("saving") {
            style_saving(&mut s.looks.borrow_mut(), plan.thieves, "always");
        }
    });
    w.rt.state.screen.locals.hold_turning(!has("stars"));
    w.pass("", 2.0);
    w.pass(&format!("rest/{motions}"), secs(2.0));
    w.done();
}

const ESCAPE: Key = Key::Escape;

fn typed<S: 'static>(rt: &mut Runtime<S>, letter: char) {
    rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Default::default() });
}

fn open_many(s: &mut Phantom) {
    let item = |n| Item { path: format!("/srv/Season/Episode {n}.mkv").into(), of: Some(n), unfinished: None, how: Show::Open };
    s.open_many = Some(OpenMany { what: What::Torrents, items: (1..=12).map(item).collect() });
}

type Action = (&'static str, fn(&Plan));

const ACTIONS: &[Action] = &[
    ("rest/nothing", |p| at_rest(p, "nothing")),
    ("rest/stars", |p| at_rest(p, "stars")),
    ("rest/onebar", |p| at_rest(p, "onebar")),
    ("rest/bars", |p| at_rest(p, "bars")),
    ("rest/stars+bars", |p| at_rest(p, "stars+bars")),
    ("rest/chosen", |p| at_rest(p, "chosen")),
    ("rest/chosen+bars", |p| at_rest(p, "chosen+bars")),
    ("rest/chosen+bars+stars", |p| at_rest(p, "chosen+bars+stars")),
    ("rest/chosen+bars+stars+live", |p| at_rest(p, "chosen+bars+stars+live")),
    ("rest/chosen+bars+live+saving", |p| at_rest(p, "chosen+bars+live+saving")),
    ("rest/stars+bars+short", |p| at_rest(p, "stars+bars+short")),
    ("scroll", |p| {
        let mut w = p.main(true, |_| {});
        w.does(|rt| rt.wheel(400.0, 400.0, -240.0));
        w.pass("", 1.0);
        w.frames("scroll", (secs(2.0) * 60.0) as u32, |w, k| w.does(|rt| rt.wheel(400.0, 400.0, if k % 160 < 80 { -24.0 } else { 24.0 })));
        w.done();
    }),
    ("hover", |p| {
        let mut w = p.main(true, |_| {});
        w.does(|rt| rt.pointer_move(400.0, 130.0));
        w.pass("", 0.5);
        w.frames("hover", 90, |w, k| {
            if k % 3 == 0 {
                w.does(|rt| rt.pointer_move(400.0 + (k % 7) as f32, 125.0 + 14.0 * (k / 3 % 20) as f32));
            }
        });
        w.done();
    }),
    ("hover-button", |p| {
        let mut w = p.main(true, |_| {});
        let (x, y) = w.middle("add-file");
        w.does(|rt| rt.pointer_move(x, y));
        w.pass("hover-button/in", 0.75);
        w.pass("hover-button/rest", secs(1.0));
        w.done();
    }),
    ("select", |p| {
        let mut w = p.main(true, |s| s.table.select("1"));
        for (k, row) in [2, 4, 6].iter().enumerate() {
            w.click(&format!("viewport/rows/{row}"));
            w.pass(if k == 0 { "" } else { "select" }, 0.75);
        }
        w.done();
    }),
    ("pane", |p| {
        let mut w = p.main(true, |_| {});
        w.does(|rt| rt.update(|s, _| s.table.select("1")));
        w.pass("pane/open", 0.75);
        w.does(|rt| rt.update(|s, _| s.table.clear_selection()));
        w.pass("pane/close", 0.75);
        w.done();
    }),
    ("tab", |p| {
        let mut w = p.main(true, |s| s.table.select("1"));
        for tab in [model::layout::PaneTab::Info, model::layout::PaneTab::Files] {
            w.does(|rt| rt.update(|s, _| s.prefs.set_tab(tab)));
            w.pass("tab", 0.75);
        }
        w.done();
    }),
    ("dialog", |p| {
        let mut w = p.main(true, |_| {});
        for name in ["", "dialog"] {
            let at = |what: &str| if name.is_empty() { String::new() } else { format!("{name}/{what}") };
            w.does(|rt| rt.update(|s, _| open_many(s)));
            w.pass(&at("open"), 0.75);
            w.pass(&at("rest"), if name.is_empty() { 0.5 } else { secs(0.5) });
            w.does(|rt| rt.update(|s, _| s.open_many = None));
            w.pass(&at("close"), 0.75);
        }
        w.done();
    }),
    ("menu", |p| {
        let mut w = p.main(true, |s| s.table.select("1"));
        for name in ["", "menu"] {
            let at = |what: &str| if name.is_empty() { String::new() } else { format!("{name}/{what}") };
            w.does(|rt| {
                rt.pointer_move(300.0, 200.0);
                rt.button_down(300.0, 200.0, PointerButton::Secondary);
                rt.button_up(300.0, 200.0, PointerButton::Secondary);
            });
            w.pass(&at("open"), 0.5);
            assert!(w.rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("row-menu-menu")), "a menu");
            w.frames(&at("move"), 60, |w, k| {
                if k % 6 == 0 {
                    w.key(Key::Down);
                }
            });
            w.key(ESCAPE);
            w.pass(&at("close"), 0.5);
        }
        w.done();
    }),
    ("popover", |p| {
        let mut w = p.main(true, |s| {
            (scenes::MAIN.iter().find(|(name, _)| *name == "thieves-notices").expect("a scene").1)(s);
            s.service = Box::new(Metered::new(torrents(p.n, false), true));
            if !p.thieves {
                for half in Appearance::BOTH {
                    s.looks.borrow_mut().set(half, ThemeHalf::defaults(crate::style::styles()[0]));
                }
            } else {
                style_on(&mut s.looks.borrow_mut(), true);
            }
        });
        w.key(ESCAPE);
        w.pass("popover/close", 0.75);
        w.does(|rt| rt.update(|s, _| s.bar.press()));
        w.pass("popover/open", 0.75);
        w.done();
    }),
    ("palette", |p| {
        let mut w = p.main(true, |s| s.table.select("1"));
        for name in ["", "palette"] {
            let at = |what: &str| if name.is_empty() { String::new() } else { format!("{name}/{what}") };
            w.does(|rt| rt.update(|s, _| model::palette::open(s)));
            w.pass(&at("open"), 0.75);
            w.pass(&at("rest"), 0.5);
            w.frames(&at("type"), 60, |w, k| {
                if k % 10 == 0 {
                    w.does(|rt| typed(rt, "move t".chars().nth(k as usize / 10).expect("a letter")));
                }
            });
            w.does(|rt| rt.update(|s, _| model::palette::close(s)));
            w.pass(&at("close"), 0.75);
        }
        w.done();
    }),
    ("type", |p| {
        let mut w = p.main(true, |_| {});
        w.click("magnet-field");
        w.pass("", 1.0);
        w.frames("type", 60, |w, k| {
            if k % 6 == 0 {
                w.does(|rt| typed(rt, 'a'));
            }
        });
        w.done();
    }),
    ("resize", |p| {
        let mut w = p.main(true, |s| s.table.select("1"));
        // Its textures stay the size they were: the counts are of the window's own work.
        w.frames("resize", 60, |w, k| {
            let by = if k < 30 { k } else { 60 - k } as f32 * 4.0;
            w.does(|rt| rt.set_viewport((SIZE.0 - by, SIZE.1 - by), 2.0));
        });
        w.done();
    }),
    ("settings", |p| {
        let mut w = p.settings("settings");
        w.pass("settings/rest", 1.0);
        for tab in [Tab::Network, Tab::General] {
            w.does(|rt| rt.update(|s, _| model::settings::show_tab(s, tab)));
            w.pass("settings/tab", 0.75);
        }
        w.done();
    }),
    ("settings-themes", |p| {
        let mut w = p.settings("thieves-settings-themes");
        w.pass("settings-themes/rest", 1.0);
        w.frames("settings-themes/scroll", 40, |w, k| w.does(|rt| rt.wheel(300.0, 300.0, if k < 20 { -16.0 } else { 16.0 })));
        w.done();
    }),
    ("settings-sheet", |p| {
        let mut w = p.settings("settings-preset-sheet");
        w.pass("settings-sheet/rest", 1.0);
        w.key(ESCAPE);
        w.pass("settings-sheet/close", 0.75);
        w.done();
    }),
];

#[test]
#[ignore = "counts, not a check: run by hand"]
fn count_the_work() {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let gpu = (var("COUNT_GPU") == "1").then(|| Rc::new(Gpu::headless()));
    let only = var("COUNT_ONLY");
    let plan = Plan { thieves: var("COUNT_LOOK") != "phantom", n: var("COUNT_N").parse().unwrap_or(15), gpu };
    for (name, run) in ACTIONS {
        if only.is_empty() || only.split(',').any(|part| name.contains(part)) {
            run(&plan);
        }
    }
}
