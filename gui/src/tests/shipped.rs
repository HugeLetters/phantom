//! The shaders Windows' release has compiled (`style/shipped.rs`, #1923): made here, by what Rune itself compiles them with as
//! Phantom runs, and the same picture with them as without.

use std::path::Path;

use rune::{Env, Runtime, ShaderSpec};

use super::FRAME;
use super::progress::in_style;
use crate::model::Phantom;
use crate::style::begun;
use crate::{poll, scenes, views};

/// The window of each style that has shaders, with all of its in it.
fn windows() -> impl Iterator<Item = Runtime<Phantom>> {
    begun().iter().map(|style| {
        let mut s = Phantom::new(crate::headless_service());
        (scenes::MAIN.iter().find(|(name, _)| *name == "demo").expect("a scene").1)(&mut s);
        let mut rt = Runtime::new(s, views::view, (960.0, 600.0), Env { system_dark: true, scale: 1.0 });
        rt.poll = Some(poll);
        in_style(&mut rt, *style);
        rt.window_focus(true);
        rt.frame(FRAME);
        rt
    })
}

fn shaders() -> Vec<ShaderSpec> {
    let mut all: Vec<ShaderSpec> = Vec::new();
    for rt in windows() {
        for drawn in rt.element_shaders() {
            if !all.iter().any(|s| s.content_hash() == drawn.spec.content_hash()) {
                all.push(drawn.spec.clone());
            }
        }
    }
    all
}

fn in_folder(dir: &Path) -> usize {
    let paths = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path());
    let count = |path: std::path::PathBuf| {
        let shader = path.extension().is_some_and(|e| e == "wgsl") && std::fs::read_to_string(&path).unwrap().contains("fn fs_main(");
        if path.is_dir() { in_folder(&path) } else { usize::from(shader) }
    };
    paths.map(count).sum()
}

/// One that isn't would be compiled at every start, with nothing said.
#[test]
fn every_shader_there_is_gets_compiled() {
    let gui = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(shaders().len(), in_folder(&gui.join("src")) + in_folder(&gui.join("../thieves/src")));
}

#[cfg(windows)]
mod compiled {
    use std::sync::Mutex;

    use rune::gpu::builtin_dxbc::{archive_blake3_hex, lookup_builtin_dxbc};
    use rune::gpu::dx12::shader::compile_hlsl_fxc;
    use rune::gpu::dx12::{Dx12WgslCompilerHooks, RootSignatureBindings, ShaderStageKind, register_wgsl_compiler};
    use rune::gpu::wgsl_hooks::{self, HlslEmitRequest};
    use rune::render::element_shader::{abi::build_base, compile_pipeline_checked};
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};

    use super::{FRAME, ShaderSpec, shaders};
    use crate::style::shipped::register;

    /// What was compiled: a shader with Rune's part, which of its two functions, and the outcome.
    static COMPILED: Mutex<Vec<(String, String, Vec<u8>)>> = Mutex::new(Vec::new());

    /// As Rune does it for a graphics card (`compile_dx12_via_hooks`), and keeps it.
    fn compile(
        source: &str,
        entry: &str,
        stage: ShaderStageKind,
        bindings: &RootSignatureBindings,
        constants: &[(&str, f64)],
        paired_vertex: Option<(&str, &str)>,
    ) -> Result<Vec<u8>, String> {
        let hlsl = (wgsl_hooks::get().ok_or("no compiler")?.emit_hlsl)(&HlslEmitRequest {
            source,
            entry_point: Some(entry),
            resource_map: &bindings.resource_map,
            sampler_index_buffers: &bindings.sampler_index_buffers,
            immediates_register: bindings.immediates.map(|(space, register, _)| (space, register)),
            special_constants_register: bindings.special_constants,
            constants,
            paired_vertex,
        })?;
        let model = if stage == ShaderStageKind::Vertex { "vs_5_1" } else { "ps_5_1" };
        let compiled = compile_hlsl_fxc(&hlsl.source, entry, model).map_err(|e| e.to_string())?;
        COMPILED.lock().unwrap().push((source.to_owned(), entry.to_owned(), compiled.clone()));
        Ok(compiled)
    }

    fn chip() -> Gpu {
        Gpu::try_new(Gpu::instance(), None).expect("Windows has a software one")
    }

    /// Builds `all` on a chip that has seen none of them, and says what that compiled.
    fn build(all: &[ShaderSpec]) -> Vec<(String, String, Vec<u8>)> {
        let gpu = chip();
        let base = build_base(&gpu.device);
        for shader in all {
            compile_pipeline_checked(&gpu.device, &base.pipeline_layout, OFFSCREEN_FORMAT, shader).unwrap();
        }
        std::mem::take(&mut COMPILED.lock().unwrap())
    }

    /// Writes them into the folder `PHANTOM_WRITE_SHADERS` names, if it's set: the release's build takes them from there.
    #[test]
    fn rune_finds_the_compiled_shaders_and_compiles_none() {
        assert!(register_wgsl_compiler(Dx12WgslCompilerHooks { compile }));
        let all = shaders();
        let mut compiled = build(&all);
        assert_eq!(compiled.len(), 2 * all.len(), "each has two functions");
        // Rune's key: half the hash of the source, and the function.
        let key = |source: &str, entry: &str| format!("{}:{entry}", &archive_blake3_hex(source.as_bytes())[..32]);
        compiled.sort_by_key(|(source, entry, _)| key(source, entry));
        let (mut shipped, mut table) = (Vec::new(), String::new());
        for (source, entry, code) in &compiled {
            table += &format!("{} {} {}\n", key(source, entry), shipped.len(), code.len());
            shipped.extend(code);
        }
        if let Some(dir) = std::env::var_os("PHANTOM_WRITE_SHADERS").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("shaders.dxbc"), &shipped).unwrap();
            std::fs::write(dir.join("shaders.txt"), &table).unwrap();
        }
        register(shipped.leak(), table.leak());
        for (source, entry, code) in &compiled {
            assert_eq!(lookup_builtin_dxbc(source, entry), Some(&**code));
        }
        let again = build(&all);
        assert!(again.is_empty(), "{} compiled again", again.len());
    }

    /// Rune's own compiling, in this process, beside what the test above makes in another.
    #[test]
    fn a_window_is_the_same_with_the_compiled_shaders() {
        let dir = tempfile::tempdir().unwrap();
        let made = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::shipped::compiled::rune_finds_the_compiled_shaders_and_compiles_none"])
            .env("PHANTOM_WRITE_SHADERS", dir.path())
            .status();
        assert!(made.unwrap().success());
        let mut windows: Vec<_> = super::windows().collect();
        // Until some letters are in the middle of their shutter.
        windows.iter_mut().for_each(|rt| (0..330).for_each(|_| _ = rt.frame(FRAME)));
        let mut draw = || {
            let gpu = chip();
            let pictures = windows.iter_mut().map(|rt| {
                let target = Offscreen::new(&gpu.device, 960, 600);
                Renderer::new(&gpu.device, OFFSCREEN_FORMAT).render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
                target.read(&gpu.device)
            });
            pictures.collect::<Vec<_>>()
        };
        let without = draw();
        let [shipped, table] = ["shaders.dxbc", "shaders.txt"].map(|file| std::fs::read(dir.path().join(file)).unwrap());
        register(shipped.leak(), String::from_utf8(table).unwrap().leak());
        for (style, (a, b)) in crate::style::begun().iter().zip(without.iter().zip(draw())) {
            let most = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max();
            let apart = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
            println!("{}: {apart} pixels apart, by {most:?}", style.id());
            assert!(most <= Some(2), "{}: {apart} pixels, by {most:?}", style.id());
        }
    }
}
