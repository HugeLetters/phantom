//! The service: runs the engine and serves `proto` requests on a Unix socket (see [`run`]).
//!
//! It is Unix-only (macOS, Linux). Windows has the stand-in `main` below, so the workspace still
//! type-checks for Windows (docs/platform-parity.md, "Windows gaps"): the socket, the engine's
//! file handling (inodes, `O_NOFOLLOW`, positioned reads) and `platform` are all Unix.

#[cfg(unix)]
mod args;
#[cfg(unix)]
mod awake;
#[cfg(unix)]
mod engine;
#[cfg(unix)]
mod lifetime;
#[cfg(unix)]
mod log;
#[cfg(unix)]
mod platform;
#[cfg(unix)]
mod run;
#[cfg(unix)]
mod settings;
#[cfg(all(unix, test))]
mod spawn_lock;
#[cfg(unix)]
mod streaming;

#[cfg(unix)]
fn main() -> anyhow::Result<()> {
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

#[cfg(not(unix))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("unsupported on Windows: the service (docs/platform-parity.md, Windows gaps)")
}
