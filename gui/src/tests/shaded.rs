//! How much Rune shades for a frame of Phantom Thieves (#1433): every pixel of the box around each thing it draws. The
//! graphics chip's time follows it, about 1.3 ms for each time over a window of 960 by 1067 points on an M3, and a frame has
//! 16.7. A long diagonal drawn as one line, or a large torn shape filled as one, shades the window over again:
//! `style/thieves/cut.rs` draws them in pieces.

use rune::render::{Instance, KIND_LAYER, KIND_LAYER_END};
use rune::{Env, RendererKind, Runtime};

use super::progress::in_style;
use super::settings::manifest;
use super::{FRAME, wait};
use crate::model::Phantom;
use crate::model::opening::{Item, OpenMany, What};
use crate::model::settings::{AppIcon, SettingsWindow};
use crate::platform::Show;
use crate::style::ThemeHalf;
use crate::style::jose::JOSE;
use crate::style::phantom::PHANTOM;
use crate::style::theme::{Appearance, Looks};
use crate::style::thieves::THIEVES;
use crate::style::{AppStyle, reload};
use crate::{poll, scenes, views};

const SIZE: (f32, f32) = (960.0, 1067.0);

/// How much of the window one thing shades.
fn area(i: &Instance, (w, h): (f32, f32)) -> Option<f32> {
    let (w, h) = (w * 2.0, h * 2.0);
    let [x0, y0, x1, y1] = i.quad_bounds().filter(|_| i.params[1] != KIND_LAYER_END)?;
    let across = x1.min(i.clip[2]).min(w) - x0.max(i.clip[0]).max(0.0);
    let down = y1.min(i.clip[3]).min(h) - y0.max(i.clip[1]).max(0.0);
    Some(across.max(0.0) * down.max(0.0) / (w * h))
}

/// How many times over the frame's things shade the window, and how many things there are.
pub(super) fn shaded<S: 'static>(rt: &Runtime<S>, size: (f32, f32)) -> (f32, usize) {
    (rt.instances.iter().filter_map(|i| area(i, size)).sum(), rt.instances.len())
}

fn main_window(scene: &str) -> Runtime<Phantom> {
    window_in(scene, &THIEVES, SIZE)
}

fn window_in(scene: &str, style: &'static dyn AppStyle, size: (f32, f32)) -> Runtime<Phantom> {
    let mut s = Phantom::new(crate::headless_service());
    (scenes::MAIN.iter().find(|(name, _)| *name == scene).expect("a scene").1)(&mut s);
    let mut rt = Runtime::new(s, views::view, size, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(poll);
    in_style(&mut rt, style);
    rt.window_focus(true);
    wait(&mut rt, 1.0);
    rt
}

fn settings_window(make: fn(&mut SettingsWindow)) -> Runtime<SettingsWindow> {
    let mut s = SettingsWindow::detached();
    s.app_icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    make(&mut s);
    // A test finds no style that's only begun by its name, as the scenes do.
    for half in Appearance::BOTH {
        s.looks.borrow_mut().set(half, ThemeHalf::defaults(&THIEVES));
    }
    let mut rt = Runtime::new(s, views::settings::view, crate::SETTINGS_SIZE, Env { system_dark: true, scale: 2.0 });
    rt.poll = Some(crate::settings_poll);
    wait(&mut rt, 1.0);
    rt
}

fn open_dialog(rt: &mut Runtime<Phantom>) {
    let item = |n| Item { path: format!("/srv/Season/Episode {n}.mkv").into(), of: Some(n), unfinished: None, how: Show::Open };
    rt.update(|s, _| s.open_many = Some(OpenMany { what: What::Torrents, items: (1..=12).map(item).collect() }));
}

/// Every frame of the palette's opening, of it open and of its leaving, over the page under it.
#[test]
fn a_palette_shades_the_window_little_more_than_its_page() {
    let mut rt = main_window("thieves");
    let (page, _) = shaded(&rt, SIZE);
    rt.update(|s, _| crate::model::palette::open(s));
    for frame in 0..60 {
        if frame == 45 {
            rt.update(|s, _| crate::model::palette::close(s));
        }
        rt.frame(FRAME);
        let (times, things) = shaded(&rt, SIZE);
        println!("palette, frame {frame}: {:.1} windows over the page's {page:.1}, {things} things", times - page);
        assert!(times < page + 3.0, "frame {frame} shades {times:.1} windows, the page {page:.1}");
    }
}

#[test]
fn a_page_shades_the_window_a_few_times_over() {
    let rt = main_window("thieves");
    let (times, things) = shaded(&rt, SIZE);
    println!("page: {times:.1} windows, {things} things");
    assert!(times < 6.0, "the page shades {times:.1} windows");
}

/// Every frame of a dialog's opening, and of it open.
#[test]
fn a_dialog_opens_without_shading_the_window_over_and_over() {
    let mut rt = main_window("thieves");
    open_dialog(&mut rt);
    for frame in 0..30 {
        rt.frame(FRAME);
        let (times, things) = shaded(&rt, SIZE);
        println!("dialog, frame {frame}: {times:.1} windows, {things} things");
        assert!(times < 12.0, "frame {frame} shades {times:.1} windows");
    }
}

#[test]
fn settings_shade_the_window_a_few_times_over() {
    for (scene, make) in scenes::SETTINGS.iter().filter(|(name, _)| name.contains("thieves")) {
        let rt = settings_window(*make);
        let (times, things) = shaded(&rt, crate::SETTINGS_SIZE);
        println!("{scene}: {times:.2} windows, {things} things");
        // The saved themes' rows draw each one's black once, on a field with no plates (#1012): 10.35 with them. The App icon's cards are 0.1.
        // Edit App icon's rows are plates, under its open picker: 17.74 on one plain card.
        // The current theme's sheet has a plate for each setting: 17.94 before Names' and Motion's (#1514).
        let most = match *scene {
            "thieves-settings-themes" => 9.9,
            "thieves-settings-customize-picker" => 19.5,
            "thieves-settings-theme" | "thieves-settings-theme-dark" | "thieves-settings-p3-picker" => 19.0,
            _ => 18.0,
        };
        assert!(times < most, "{scene} shades {times:.2} windows");
    }
}

/// A torrent's menu, over the page: as it opens, as its lit row moves, and at rest.
#[test]
fn a_menu_shades_little_over_its_page() {
    let mut rt = main_window("thieves");
    let (page, page_things) = shaded(&rt, SIZE);
    rt.pointer_move(300.0, 150.0);
    rt.button_down(300.0, 150.0, rune::PointerButton::Secondary);
    rt.button_up(300.0, 150.0, rune::PointerButton::Secondary);
    let most = |rt: &mut Runtime<Phantom>, what: &str, frames: usize| {
        let mut worst = (0.0_f32, 0);
        for _ in 0..frames {
            rt.frame(FRAME);
            let (times, things) = shaded(rt, SIZE);
            worst = (worst.0.max(times - page), worst.1.max(things.saturating_sub(page_things)));
        }
        println!("{what}: at most {:.2} windows and {} things over the page's {page:.1} and {page_things}", worst.0, worst.1);
        assert!(worst.0 < 0.6, "{what} shades {:.2} windows more", worst.0);
    };
    most(&mut rt, "opening", 20);
    assert!(rt.elements().iter().any(|e| e.role == "menu"), "open");
    for _ in 0..4 {
        rt.key(rune::KeyEvent { key: rune::Key::Down, mods: rune::Mods::default() });
        most(&mut rt, "a row change", 12);
    }
    most(&mut rt, "at rest", 1);
}

/// What a frame is made of, the largest first: run it to see where a window's shading goes.
#[test]
#[ignore = "prints, checks nothing"]
fn what_is_shaded() {
    for scene in ["thieves", "thieves-notices", "thieves-details", "thieves-row-menu"] {
        parts(scene, &main_window(scene), SIZE);
    }
    let mut rt = main_window("thieves");
    open_dialog(&mut rt);
    for _ in 0..12 {
        rt.frame(FRAME);
    }
    parts("a dialog opening", &rt, SIZE);
    for (scene, make) in scenes::SETTINGS.iter().filter(|(name, _)| ["settings-thieves", "thieves-settings-theme"].contains(name)) {
        parts(scene, &settings_window(*make), crate::SETTINGS_SIZE);
    }
}

fn parts<S: 'static>(name: &str, rt: &Runtime<S>, size: (f32, f32)) {
    let mut by = std::collections::BTreeMap::<(String, [u32; 4]), (usize, f32)>::new();
    for i in &rt.instances {
        let Some(area) = area(i, size) else { continue };
        let sum = by.entry((format!("{:?}", i.kind()), i.fill.map(|c| (c * 100.0) as u32))).or_default();
        *sum = (sum.0 + 1, sum.1 + area);
    }
    let mut by: Vec<_> = by.into_iter().collect();
    by.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    println!("{name}: {:.1} windows", shaded(rt, size).0);
    for ((kind, color), (n, area)) in by.into_iter().take(14) {
        println!("  {area:.2}  {n} × {kind} {color:?}");
    }
}

/// What's drawn as one, each a picture of its own, that's at least `part` of the window.
fn layers(rt: &Runtime<Phantom>, part: f32, size: (f32, f32)) -> usize {
    rt.instances.iter().filter(|i| i.params[1] == KIND_LAYER && area(i, size).is_some_and(|area| area >= part)).count()
}

/// No pass of the chip's is for a picture with nothing in it. In Phantom's look each column's edge, raised out of the list's
/// rounded panel, had one as large as the list: seven, and four times the chip's work. A shader's own holds nothing either,
/// and isn't plain.
#[test]
fn no_picture_is_empty() {
    let plain = |i: &Instance| i.params[1] == KIND_LAYER && i.params[3] == 0.0;
    for style in [&PHANTOM as &dyn AppStyle, &THIEVES, reload::BOTH[0], reload::BOTH[1]] {
        let rt = window_in("thieves", style, (960.0, 600.0));
        let empty = rt.instances.windows(2).filter(|two| plain(&two[0]) && two[1].params[1] == KIND_LAYER_END).count();
        assert_eq!(empty, 0, "{}", style.name());
    }
}

/// Persona 3 Reload's splash hides the pane and the list's rows ahead of its front with one drawing each, of the front and of
/// the title bar. With one for either there were nine pictures as large as the pane on every frame, not five.
#[test]
fn a_reload_pane_opens_in_as_few_layers_as_it_takes() {
    const SIZE: (f32, f32) = (1200.0, 800.0);
    for style in reload::BOTH {
        let mut rt = window_in("thieves", style, SIZE);
        // The scenery has layers of its own while a picture of it is made.
        rt.state.screen.locals.hold_turning(true);
        rt.update(|s, _| s.table.clear_selection());
        wait(&mut rt, 1.0);
        let still = layers(&rt, 0.1, SIZE);
        rt.update(|s, _| s.table.select("0"));
        let mut most = 0;
        for _ in 0..60 {
            rt.frame(FRAME);
            most = most.max(layers(&rt, 0.1, SIZE));
        }
        assert!(most > still, "it opens");
        assert!(most <= still + 5, "{style}: {most} layers, {still} before");
        assert_eq!(layers(&rt, 0.1, SIZE), still, "none is left");
    }
}

/// Feathers in one opaque color need no picture of their own, and the panel is uncovered by one drawing no larger than itself.
#[test]
fn a_dark_hour_dialog_opens_in_as_few_layers_as_it_takes() {
    const SIZE: (f32, f32) = (1200.0, 800.0);
    let mut rt = window_in("thieves", reload::BOTH[1], SIZE);
    open_dialog(&mut rt);
    let mut most = 0;
    for _ in 0..30 {
        rt.frame(FRAME);
        let as_one = |i: &&Instance| i.params[1] == KIND_LAYER && (i.fill[3] < 1.0 || !i.layer_blend_mode().is_normal());
        let large = |i: &&Instance| area(i, SIZE).is_some_and(|area| area >= 0.05);
        most = most.max(rt.instances.iter().filter(as_one).filter(large).count());
    }
    assert!((1..=3).contains(&most), "{most} layers");
}

/// A large window's scenery is in pieces, none of which takes the graphics chip a whole frame. One too large for Rune to keep
/// a picture of its scenery has most of it kept: the rest is shaded on every frame of what else moves.
#[test]
fn a_reload_window_has_its_scenery_in_as_many_pieces_as_it_takes() {
    for style in reload::BOTH {
        for (size, strips) in [((960.0, 600.0), 1), ((1280.0, 800.0), 2), ((1728.0, 1080.0), 3), ((1728.0, 2000.0), 2)] {
            let rt = window_in("thieves", style, size);
            let all: Vec<_> = rt.element_shaders().iter().map(|s| s.logical_size).filter(|[w, _]| *w == size.0).collect();
            assert_eq!((all.len(), all.iter().map(|[_, h]| h).sum::<f32>()), (strips, size.1), "{style}: {all:?}");
        }
    }
}

/// The shaders of `style`'s scenery are compiled: until then none of its pictures is kept.
fn compiled(rt: &mut Runtime<Phantom>, style: &'static dyn AppStyle) {
    let shaders = ThemeHalf::defaults(style).build().shaders;
    assert!(!shaders.is_empty(), "{}", style.name());
    for shader in shaders {
        rt.set_shader_status(shader, rune::ShaderStatus::Ready);
    }
    rt.frame(FRAME);
}

/// The moving backgrounds a frame draws that Rune has no picture of yet: how much of the window the chip shades for them, and
/// what it's kept by. Anything in a kept picture is drawn from it while its key is one of `kept`, the last frame's.
fn background(rt: &Runtime<Phantom>, kept: &mut Vec<[u32; 8]>) -> f32 {
    const CACHED: f32 = 1.0;
    let (mut open, mut now, mut shades) = (Vec::new(), Vec::new(), 0.0);
    let shaders = rt.element_shaders();
    for (n, i) in rt.instances.iter().enumerate() {
        if i.params[1] == KIND_LAYER {
            let key: [u32; 8] = std::array::from_fn(|k| if k < 4 { i.radii[k] } else { i.uv[k - 4] }.to_bits());
            open.push((i.params[3] == CACHED).then_some(key));
            // A background's own, not its helper's or a row's.
            let to_the_right = i.quad_bounds().is_some_and(|[_, _, right, _]| right >= rt.viewport().0 * 2.0);
            if to_the_right && shaders.iter().any(|s| s.layer_instance as usize == n) {
                let key = open.iter().flatten().next().copied();
                if key.is_none_or(|key| !kept.contains(&key)) {
                    shades += area(i, rt.viewport()).unwrap_or_default();
                }
                now.extend(key);
            }
        } else if i.params[1] == KIND_LAYER_END {
            open.pop();
        }
    }
    *kept = now;
    shades
}

/// A moving background's picture is kept until its next, a few times a second: a frame that the list scrolls in, or a dialog
/// opens in, draws the last one. Shaded for each, Persona 3's take 8 ms of the chip's 16.7, at 1728 by 1080 points.
#[test]
fn a_moving_background_is_shaded_only_for_its_own_pictures() {
    const SIZE: (f32, f32) = (1728.0, 1080.0);
    const FRAMES: usize = 60;
    let mut over = Vec::new();
    for style in [&THIEVES as &dyn AppStyle, reload::BOTH[0], reload::BOTH[1]] {
        let scrolls = |rt: &mut Runtime<Phantom>, n: usize| rt.wheel(600.0, 400.0, if n % 20 < 10 { -6.0 } else { 6.0 });
        let opens = |rt: &mut Runtime<Phantom>, n: usize| {
            if n == 0 {
                open_dialog(rt)
            }
        };
        for (what, each) in [("the list scrolls", &scrolls as &dyn Fn(&mut Runtime<Phantom>, usize)), ("a dialog opens", &opens)] {
            let mut rt = window_in("thieves", style, SIZE);
            compiled(&mut rt, style);
            let (mut kept, mut shaded, mut times) = (Vec::new(), 0, 0.0);
            background(&rt, &mut kept);
            for n in 0..FRAMES {
                each(&mut rt, n);
                rt.frame(FRAME);
                let shades = background(&rt, &mut kept);
                shaded += usize::from(shades > 0.0);
                times += shades;
            }
            println!("{}, {what}: shaded in {shaded} of {FRAMES} frames, {times:.1} windows", style.name());
            // 15 pictures a second at most, and a few more as what covers Phantom Thieves' stars sets off. Persona 3 has fewer,
            // in three frames each: no more of the window is shaded for it.
            if !(4..=25).contains(&shaded) || times > 10.0 {
                over.push(format!("{}, {what}: {shaded} of {FRAMES} frames, {times:.1} windows", style.name()));
            }
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}

/// A picture of what a shader draws is kept only once the shader is compiled: one kept before shows nothing of it, and where it
/// stands still, as under Reduce Motion, it would show so for good.
#[test]
fn a_shaded_picture_is_kept_once_its_shader_is_ready() {
    let kept = |rt: &Runtime<Phantom>| rt.instances.iter().filter(|i| i.params[1] == KIND_LAYER && i.params[3] == 1.0).count();
    for style in [&THIEVES as &dyn AppStyle, &JOSE, reload::BOTH[0], reload::BOTH[1]] {
        let mut rt = window_in("thieves", style, (960.0, 600.0));
        let before = kept(&rt);
        compiled(&mut rt, style);
        assert!(kept(&rt) > before, "{}: {before} kept before", style.name());
    }
}

/// A window drawn on the processor has no shader in it: its first pictures on Windows and Linux, and all of them without a
/// graphics card. With one in the first picture Rune waits for the graphics chip and shows an empty window meanwhile, and without
/// a card that's up to a minute (#1910). The scenery comes once the chip draws the window, and not before.
#[test]
fn a_window_drawn_on_the_processor_has_no_shader() {
    for style in [&THIEVES as &dyn AppStyle, &JOSE, reload::BOTH[0], reload::BOTH[1]] {
        let mut rt = window_in("thieves-details", style, (960.0, 600.0));
        for (kind, shaded) in [(RendererKind::Gpu, true), (RendererKind::Cpu, false), (RendererKind::Gpu, true)] {
            rt.set_renderer_kind(kind);
            rt.frame(FRAME);
            assert_eq!(!rt.element_shaders().is_empty(), shaded, "{}, on the {kind:?}", style.name());
        }
    }
}
