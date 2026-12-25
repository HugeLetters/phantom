//! What the moving stars cost the CPU, headless (#1012, round 3): `P5_BENCH=1` with `P5_GROUND`, `P5_STARS`,
//! `P5_WIN` and `P5_SCENE` as for a picture. Prints the main thread's CPU time per frame at 2x: `frame` is
//! Rune's (the view where it runs, layout, painting), `encode` the upload and the GPU's orders. What the
//! GPU does isn't in it.

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Cx, El, Env, Live, Runtime, el};

use crate::common::{S, Theme, set_theme};
use crate::foundation::{grounds, star_field, text_r4};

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
    // By paths each frame needs the view again; by the shader only a number changes.
    let by_paths = std::env::var("P5_STARS_BY").as_deref() == Ok("paths");
    let live = Live::new(0.0f32);
    if !by_paths {
        star_field::drive(&live);
    }
    let (mut frames, mut encodes) = (vec![], vec![]);
    let mut commits = 0;
    for k in 0..360u32 {
        let t = f64::from(k) / 60.0;
        star_field::set_clock(t);
        let a = spent();
        if by_paths {
            rt.invalidate();
        } else {
            live.set((t / star_field::GAME_CYCLE).fract() as f32);
        }
        rt.frame(1.0 / 60.0);
        let b = spent();
        renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
        let c = spent();
        gpu.device.poll(rune::wgpu::PollType::wait_indefinitely()).unwrap();
        if k == 59 {
            commits = rt.stats.commits;
        }
        if k >= 60 {
            frames.push(b - a);
            encodes.push(c - b);
        }
    }
    let views = rt.stats.commits - commits;
    let mut both: Vec<f64> = frames.iter().zip(&encodes).map(|(a, b)| a + b).collect();
    let mid = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        (v[v.len() / 2], v[v.len() * 95 / 100])
    };
    let (f, e, a) = (mid(&mut frames), mid(&mut encodes), mid(&mut both));
    println!(
        "BENCH {} {w}x{h} {}: frame {:.3} + encode {:.3} = {:.3} ms (95%: {:.3}), {} shapes, views run in 300 frames: {views}",
        std::env::var("P5_SCENE").unwrap_or_default(),
        if by_paths { "paths" } else { "shader" },
        f.0,
        e.0,
        a.0,
        a.1,
        rt.instances.len(),
    );
}
