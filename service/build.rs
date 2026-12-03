//! Asks the linker for a build id (`.note.gnu.build-id`) on Linux, which `proto::files::exe_id` reads
//! as the service's identity instead of hashing the whole executable (#746). Here, not in
//! `.cargo/config.toml`, because `RUSTFLAGS` (which `scripts/package-linux.sh` sets) replaces
//! that file's flags; this reaches every build, and `cc`, clang and Zig's linker all take it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,--build-id=sha1");
    }
}
