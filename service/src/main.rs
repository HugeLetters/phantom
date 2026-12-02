//! The service: runs the engine and serves `proto` requests on a Unix socket (see [`run`]).
//!
//! It is Unix-only (macOS, Linux). Windows has the stand-in `main` below, so the workspace still
//! type-checks for Windows (docs/platform-parity.md, "Windows gaps"): the socket, the engine's
//! file handling (inodes, `O_NOFOLLOW`, positioned reads) and `platform` are all Unix.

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
fn main() -> anyhow::Result<()> {
    run::main()
}

#[cfg(not(unix))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("unsupported on Windows: the service (docs/platform-parity.md, Windows gaps)")
}
