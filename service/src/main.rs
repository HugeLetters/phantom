//! The service: runs the engine and serves `proto` requests on a Unix socket (see [`run`]).
//!
//! It runs on macOS and Linux. On Windows it runs in Phantom's own tests: `main` refuses to start for a person until Phantom is
//! finished there (docs/platform-parity.md, "Windows gaps").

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
    // Before the data dir, the log or anything else is touched: an argument is never a start.
    match args::instead(std::env::args_os().skip(1)) {
        None => {
            // From Cargo's build folder, only on a data dir it was told (#1088).
            proto::build_folder::require_data_dir();
            if let Some(why) = proto::platform::unfinished() {
                anyhow::bail!(why);
            }
            // SAFETY: no other thread runs yet.
            unsafe { platform::leave_start_folder()? };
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
