//! What a look keeps as one picture (Rune's `El::cache`) is whole. In something turned, Rune draws a kept picture with only what
//! shows of it then, and shows that again for as long as what's in it is the same: one kept while something cuts it stays cut
//! when more of it shows. A pressed button lost its letters so, as its wipe uncovered them, and one scrolled into sight (#1864).
//!
//! Each test draws a window frame by frame, as the app does, and compares its last frame with the same one drawn by a chip that
//! has seen none before it. They need a graphics chip, and pass where there's none.

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Color, El, Env, Runtime, el};

use super::FRAME;
use crate::model::settings::{AppIcon, SettingsWindow};
use crate::style::theme::{Appearance, Looks};
use crate::style::{AppStyle, Look, ThemeHalf, begun, styles};
use crate::ui::{HalfPicture, Icon, Locals, PictureOf, ToggleKind, Ui};
use crate::{scenes, views};

/// A chip, if this machine has one.
fn chip() -> Option<Gpu> {
    Gpu::try_new(Gpu::instance(), None).inspect_err(|e| println!("not checked, no graphics chip: {e}")).ok()
}

/// A window's pictures as the chip draws them, one after another.
struct Screen<'a> {
    gpu: &'a Gpu,
    renderer: Renderer,
    target: Offscreen,
}

impl<'a> Screen<'a> {
    fn new(gpu: &'a Gpu, (w, h): (f32, f32)) -> Self {
        let target = Offscreen::new(&gpu.device, w as u32 * 2, h as u32 * 2);
        Screen { gpu, renderer: Renderer::new(&gpu.device, OFFSCREEN_FORMAT), target }
    }

    fn draw<S: 'static>(&mut self, rt: &mut Runtime<S>) {
        self.renderer.render_runtime_to_offscreen(&self.gpu.device, &self.gpu.queue, &self.target, rt);
    }

    /// How many pixels of its last frame another chip draws otherwise.
    fn apart(&self, other: &Screen) -> usize {
        let [a, b] = [self, other].map(|s| s.target.read(&s.gpu.device));
        a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24)).count()
    }
}

fn all() -> impl Iterator<Item = &'static dyn AppStyle> {
    let more = begun().iter().filter(|b| styles().iter().all(|s| s.id() != b.id()));
    styles().iter().chain(more).copied()
}

const SIZE: (f32, f32) = (260.0, 110.0);
/// On the control, near its left end.
const AT: (f32, f32) = (120.0, 55.0);
const KINDS: [&str; 10] = ["primary", "secondary", "destructive", "small", "quiet", "keys", "dropdown", "picture", "checkbox", "switch"];
/// What's done to a control, and the frames after it.
const STEPS: [(&str, usize); 4] = [("hovered", 30), ("held", 60), ("let go", 60), ("left", 60)];

struct One {
    ui: Ui,
    locals: Locals,
    kind: &'static str,
    on: bool,
}

fn one(s: &One, cx: &mut rune::Cx<One>) -> El {
    s.locals.begin();
    let ui = s.ui.in_window(&s.locals);
    ui.motion(cx);
    let button = ui.button("p", if s.kind == "picture" { "" } else { "Use Existing" });
    let button = match s.kind {
        "primary" => button.primary(),
        "destructive" => button.destructive(),
        "small" => button.small(),
        "quiet" => button.ghost(),
        "keys" => button.hint(Some("⇧⌘Z".into())),
        "dropdown" => button.opens(false),
        "picture" => button.picture(HalfPicture {
            side: kit::CHIP,
            glyph: Icon::Dark,
            of: PictureOf::Appearance,
            pages: vec![Color::BLACK],
            texts: vec![Color::WHITE],
            accent: Color::WHITE,
        }),
        _ => button,
    };
    let control = match s.kind {
        "checkbox" => ui.toggle("p", "All", s.on, ToggleKind::Checkbox).on_toggle(|s: &mut One| s.on = !s.on).build(),
        "switch" => ui.toggle("p", "UPnP", s.on, ToggleKind::Switch).on_toggle(|s: &mut One| s.on = !s.on).build(),
        _ => button.on_press(|_: &mut One| {}).build(),
    };
    el().w_full().h_full().fill(Color::srgb(0x404040)).center().child(control)
}

fn control(style: &'static dyn AppStyle, kind: &'static str) -> Runtime<One> {
    let ui = Look::build(&ThemeHalf::defaults(style)).ui;
    let mut rt = Runtime::new(One { ui, locals: Locals::default(), kind, on: false }, one, SIZE, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(|s, now, tx| s.locals.poll(now, tx));
    rt.update(|_, tx| crate::style::add_fonts(tx));
    rt.state.locals.set_focused(true);
    (0..20).for_each(|_| _ = rt.frame(FRAME));
    rt
}

fn does(rt: &mut Runtime<One>, what: &str) {
    match what {
        "hovered" => rt.pointer_move(AT.0, AT.1),
        "held" => rt.pointer_down(AT.0, AT.1),
        "let go" => rt.pointer_up(AT.0, AT.1),
        _ => rt.pointer_move(1.0, 1.0),
    }
}

/// Held, and after: every letter and every mark is there, whatever its look wipes over it.
#[test]
fn a_control_is_whole_as_its_held_and_let_go() {
    let Some(gpu) = chip() else { return };
    let mut lost = Vec::new();
    for (style, kind) in all().flat_map(|style| KINDS.map(|kind| (style, kind))) {
        let (mut shown, mut screen) = (control(style, kind), Screen::new(&gpu, SIZE));
        screen.draw(&mut shown);
        for (n, (what, frames)) in STEPS.iter().enumerate() {
            does(&mut shown, what);
            for _ in 0..*frames {
                shown.frame(FRAME);
                screen.draw(&mut shown);
            }
            let (mut anew, mut whole) = (control(style, kind), Screen::new(&gpu, SIZE));
            for (what, frames) in &STEPS[..=n] {
                does(&mut anew, what);
                (0..*frames).for_each(|_| _ = anew.frame(FRAME));
            }
            whole.draw(&mut anew);
            let apart = screen.apart(&whole);
            if apart > 0 {
                lost.push(format!("{} {kind}, {what}: {apart} pixels", style.id()));
            }
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

const SETTINGS: (f32, f32) = (700.0, 240.0);

fn settings(style: &'static dyn AppStyle, scene: &str) -> Runtime<SettingsWindow> {
    let mut s = SettingsWindow::detached();
    s.app_icon = AppIcon::new(Some(super::settings::manifest()), None, Looks::default().app_icons(), |_| {});
    (scenes::SETTINGS.iter().find(|(name, _)| *name == scene).expect("a scene").1)(&mut s);
    for half in Appearance::BOTH {
        s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
    }
    let mut rt = Runtime::new(s, views::settings::view, SETTINGS, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(crate::settings_poll);
    rt.update(|_, tx| crate::style::add_fonts(tx));
    rt.set_system_reduced_motion(true);
    (0..30).for_each(|_| _ = rt.frame(FRAME));
    rt
}

/// Scrolls to its end, a little a frame, and tells `seen` of each frame.
fn scroll(rt: &mut Runtime<SettingsWindow>, mut seen: impl FnMut(&mut Runtime<SettingsWindow>)) {
    for frame in 0..140 {
        if frame < 110 {
            rt.wheel(350.0, 150.0, -7.0);
        }
        rt.frame(FRAME);
        seen(rt);
    }
}

/// What comes into sight past a list's edge, a letter at a time, is whole once it's there.
#[test]
fn what_scrolls_into_sight_is_whole() {
    let Some(gpu) = chip() else { return };
    // Windows draws in software where there's no chip, as on GitHub's runner, and isn't through these frames in 5 minutes.
    // What's checked is the same code on every system.
    if cfg!(windows) && gpu.adapter.get_info().device_type == rune::wgpu::DeviceType::Cpu {
        println!("not checked, Windows draws in software");
        return;
    }
    let mut lost = Vec::new();
    for (style, scene) in all().flat_map(|style| ["thieves-settings-themes", "thieves-settings-theme"].map(|scene| (style, scene))) {
        let (mut shown, mut screen) = (settings(style, scene), Screen::new(&gpu, SETTINGS));
        screen.draw(&mut shown);
        scroll(&mut shown, |rt| screen.draw(rt));
        let (mut anew, mut whole) = (settings(style, scene), Screen::new(&gpu, SETTINGS));
        scroll(&mut anew, |_| {});
        whole.draw(&mut anew);
        let apart = screen.apart(&whole);
        if apart > 0 {
            lost.push(format!("{}, {scene}: {apart} pixels", style.id()));
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}
