//! Asks the linker for a build id (`.note.gnu.build-id`) on Linux, which `proto::files::exe_id` reads
//! as the service's identity instead of hashing the whole executable (#746). Here, not in
//! `.cargo/config.toml`, because `RUSTFLAGS` (which `scripts/package-linux.sh` sets) replaces
//! that file's flags; this reaches every build, and `cc`, clang and Zig's linker all take it. On Windows it asks for debug info
//! (a file beside the executable), whose id is in the executable's headers: rustc does so by itself today, whatever the profile.
//! And its icon, name and version there.

#[path = "../windows/program.rs"]
mod program;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    program::describe("Phantom service");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,--build-id=sha1");
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/DEBUG");
    }
}
