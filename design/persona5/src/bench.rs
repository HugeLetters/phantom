//! What the moving stars cost the CPU, headless (#1012, round 3): `P5_BENCH=1` with `P5_GROUND`, `P5_STARS`,
//! `P5_WIN` and `P5_SCENE` as for a picture. Prints the main thread's CPU time per frame at 2x: `frame` is
//! Rune's (the view where it runs, layout, painting), `encode` the upload and the GPU's orders. What the
//! GPU does isn't in it.

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Cx, El, Env, Live, Runtime, el};

use crate::common::{S, Theme, set_theme};
use crate::foundation::{grounds, star_field, text_r4};

/// Frames timed, after 60 to warm up. The kernel counts a thread's time in steps, so only the mean tells.
const FRAMES: u32 = 600;

/// CPU time this thread has had, in milliseconds (Linux).
fn spent() -> f64 {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").expect("Linux");
    s.split(' ').next().unwrap().parse::<f64>().unwrap() / 1e6
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    if std::env::var("P5_SCENE").as_deref() == Ok("ground") {
        let (w, h) = crate::win();
        return el().size(w, h).child(grounds::dir().window((w, h), None, true, 9.0, 9.0, false));
    }
    text_r4::view(s, cx.is_reduced_motion())
}

pub fn run() {
    set_theme(Theme::PhantomThieves);
    let (w, h) = crate::win();
    let gpu = Gpu::headless();
    let size = ((w * 2.0) as u32, (h * 2.0) as u32);
    let mut state = S::new();
    text_r4::scene(&mut state);
    state.t = 1.6;
    let mut rt = Runtime::new(state, view, (w, h), Env::new(true, 2.0));
    for f in crate::system_fonts() {
        rt.add_font(f.to_vec());
    }
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let target = Offscreen::new(&gpu.device, size.0, size.1);
    // By paths each frame needs the view again; by the shader only a number changes; an effect slot, which a
    // compositor of the app's paints, changes nothing in Rune (its own one draw isn't in the time).
    let by = std::env::var("P5_STARS_BY").unwrap_or_else(|_| "shader".into());
    let live = Live::new(0.0f32);
    if by == "shader" {
        star_field::drive(&live);
    }
    let (mut frames, mut encodes) = (0.0, 0.0);
    let mut commits = 0;
    let mut wants_more = false;
    for k in 0..60 + FRAMES {
        let t = f64::from(k) / 60.0;
        star_field::set_clock(t);
        let a = spent();
        match &*by {
            "paths" => rt.invalidate(),
            "shader" => {
                live.set((t / star_field::GAME_CYCLE).fract() as f32);
            }
            _ => {}
        }
        wants_more = rt.frame(1.0 / 60.0);
        let b = spent();
        if by == "slot" {
            let (device, queue) = (&gpu.device, &gpu.queue);
            renderer.upload_images(device, queue, &mut rt.images);
            renderer.set_fade_stops(rt.fade_stops());
            renderer.prepare(device, queue, &mut rt.text.atlas, &rt.instances, size);
            let mut encoder = device.create_command_encoder(&Default::default());
            let mut met = 0;
            renderer.draw_with(&mut encoder, &target.view, rt.clear_color(), &mut |_, _| met += 1);
            assert_eq!(met, 1, "the slot is on screen");
            queue.submit([encoder.finish()]);
        } else {
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        }
        let c = spent();
        gpu.device.poll(rune::wgpu::PollType::wait_indefinitely()).unwrap();
        if k < 60 {
            commits = rt.stats.commits;
        } else {
            frames += b - a;
            encodes += c - b;
        }
    }
    let n = f64::from(FRAMES);
    println!(
        "BENCH {:6} {w}x{h} {by:6} frame {:6.2} + encode {:5.2} = {:6.2} ms a frame; {:6} shapes, the view ran {} times; more to come: {wants_more}",
        std::env::var("P5_SCENE").unwrap_or_default(),
        frames / n,
        encodes / n,
        (frames + encodes) / n,
        rt.instances.len(),
        rt.stats.commits - commits,
    );
}
