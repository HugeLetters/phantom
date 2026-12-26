//! The service: runs the engine and serves `proto` requests on a Unix socket (see [`run`]).
//!
//! It runs on macOS and Linux. On Windows it only type-checks: `platform` there is stand-ins, so
//! `main` refuses to start (docs/platform-parity.md, "Windows gaps"), and its unit tests, most of
//! which start an engine, aren't compiled.

#![cfg(not(all(test, windows)))]
// Tests stand for the person, who removes folders as they like (clippy.toml).
#![cfg_attr(test, allow(clippy::disallowed_methods))]

mod args;
mod awake;
mod engine;
mod lifetime;
mod log;
mod platform;
mod run;
mod settings;
#[cfg(test)]
mod spawn_lock;
mod streaming;

fn main() -> anyhow::Result<()> {
    if cfg!(windows) {
        anyhow::bail!("unsupported on Windows: the service (docs/platform-parity.md, Windows gaps)");
    }
    // Before the data dir, the log or anything else is touched: an argument is never a start.
    match args::instead(std::env::args_os().skip(1)) {
        None => {
            // From Cargo's build folder, only on a data dir it was told (#1088).
            proto::build_folder::require_data_dir();
            run::main()
        }
        Some(args::Instead::Usage(usage)) => {
            print!("{usage}");
            Ok(())
        }
        Some(args::Instead::Refuse(said)) => {
            eprint!("{said}");
            std::process::exit(2)
        }
    }
}
