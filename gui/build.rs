//! Windows: gives phantom-gui.exe its icon, name and version.

#[path = "../windows/program.rs"]
mod program;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    program::describe("Phantom");
}
