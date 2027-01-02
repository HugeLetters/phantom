//! Windows: gives phantom-gui.exe its icon, name and version, and the release's its shaders compiled.

#[path = "../windows/program.rs"]
mod program;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // The release on Windows is built with its shaders compiled (`src/style/shipped.rs`).
    println!("cargo:rerun-if-env-changed=PHANTOM_SHADERS");
    println!("cargo:rustc-check-cfg=cfg(shipped_shaders)");
    if std::env::var_os("PHANTOM_SHADERS").is_some() {
        println!("cargo:rustc-cfg=shipped_shaders");
    }
    program::describe("Phantom");
}
