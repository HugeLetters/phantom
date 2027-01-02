//! Windows: the styles' shaders, compiled as Phantom was built (#1923). Rune compiles a shader with Windows' own compiler, which
//! takes seconds for a scenery's, at every start. Handed over compiled, Rune finds one by a hash of its source, its own part
//! included, and compiles as ever what it doesn't find: after a change to a shader or to Rune, and in a build without them.
//!
//! The release has them: `gui/src/tests/shipped.rs` writes them into a folder, and a build told that folder in `PHANTOM_SHADERS`
//! takes them in.

/// Hands Rune the compiled shaders, if this build has them. Before the first window.
pub fn hand_over() {
    #[cfg(shipped_shaders)]
    register(
        include_bytes!(concat!(env!("PHANTOM_SHADERS"), "/shaders.dxbc")),
        include_str!(concat!(env!("PHANTOM_SHADERS"), "/shaders.txt")),
    );
}

/// `shaders` one after another, and in `table` a line for each: its key, where it starts and how long it is, sorted by key.
#[cfg(any(shipped_shaders, all(test, windows)))]
pub fn register(shaders: &'static [u8], table: &'static str) {
    let entries = table.lines().map(|line| {
        let mut parts = line.split(' ');
        let mut next = || parts.next().expect("a key and two numbers");
        let (key, [byte_offset, byte_len]) = (next(), [(); 2].map(|()| next().parse().expect("a number")));
        rune::gpu::BuiltinDxbcEntry { key, byte_offset, byte_len }
    });
    rune::gpu::register_builtin_dxbc_library(shaders, entries.collect::<Vec<_>>().leak());
}
