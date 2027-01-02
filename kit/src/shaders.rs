//! What a window can do with its look's shaders.

use rune::{Cx, El, ElementShader};

/// What a window can do with its look's shaders just now ([`crate::Ui::shaders`]). A style puts a shader on an element only
/// with [`Shaders::on`], and keeps a picture of one only with [`Shaders::keep`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shaders {
    /// None runs: the window is drawn on the processor, as its first pictures are on Windows and Linux, and all of them
    /// without a graphics card. Rune would hold a first picture with a shader in it back until the graphics chip is ready, and
    /// without a card until Windows' stand-in for one is, for a minute with nothing in the window.
    Off,
    /// They may not be compiled yet: an element shows without its own until it is. In a headless run, whose every frame
    /// waits for its shaders, it's always this.
    #[default]
    Compiling,
    /// The look's are compiled.
    Ready,
}

impl Shaders {
    /// What the window of `cx` can do with `all`, its look's. Its view is built again once that changes.
    pub(crate) fn of<S>(cx: &Cx<S>, all: &[&'static crate::style::Shader]) -> Self {
        SEEN.with_borrow_mut(|seen| {
            if !std::mem::replace(&mut seen.1, true) {
                eprintln!("VIEW {}", now());
            }
            for (spec, ready) in &mut seen.0 {
                if !*ready && cx.is_shader_ready(spec) {
                    *ready = true;
                    eprintln!("READY {} {}", now(), spec.source().len());
                }
            }
        });
        if cx.renderer_kind().is_cpu() {
            Shaders::Off
        } else if all.iter().all(|shader| cx.is_shader_ready(shader)) {
            Shaders::Ready
        } else {
            Shaders::Compiling
        }
    }

    /// `el` with `shader` on it, or as it is where none runs.
    pub fn on(self, el: El, shader: ElementShader) -> El {
        SEEN.with_borrow_mut(|seen| {
            if self != Shaders::Off && !seen.0.iter().any(|(s, _)| s.content_hash() == shader.spec().content_hash()) {
                eprintln!("SEEN {} {}", now(), shader.spec().source().len());
                seen.0.push((shader.spec().clone(), false));
            }
        });
        if self == Shaders::Off { el } else { el.shader(shader) }
    }

    /// `el`, which a shader draws in, its picture kept by Rune (`El::cache`) once the shader is compiled. Rune keeps what's drawn
    /// without it just the same, and a picture that stands still would never get it.
    pub fn keep(self, el: El) -> El {
        if self == Shaders::Ready { el.cache() } else { el }
    }
}

thread_local!(static SEEN: std::cell::RefCell<(Vec<(rune::ShaderSpec, bool)>, bool)> = const { std::cell::RefCell::new((Vec::new(), false)) });
fn now() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
}
