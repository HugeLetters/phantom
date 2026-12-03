//! The engine's own machines. A torrent's lifecycle is the shared one (the `lifecycle` crate, [ADR 0006]),
//! which the GUI's fake service runs too, called by its name; its librqbit side ([`librqbit`]) is the engine's own.
//!
//! [ADR 0006]: ../../../docs/adr/0006-torrent-lifecycle-as-an-actor.md

pub mod add;
pub mod letgo;
pub mod librqbit;
