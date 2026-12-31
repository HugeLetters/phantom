//! The contract between the service and its clients: every request a client can make, every
//! answer, and the data they carry. Pure data, except [`files`], which holds all of proto's I/O, and [`platform`], where the user's folders are; clients reach the service
//! through the `client` crate. Data, not sentences: a refusal is a [`Refusal`] with its facts, which `client` words.
//!
//! Two rules live here too, as every program must judge them alike:
//!
//! - **Build folder** ([`build_folder`]): a program run from Cargo's build folder refuses to start
//!   without `PHANTOM_DATA_DIR`.
//! - **Place** ([`layout`]): where a torrent's files may be placed inside its own folder, no two at one
//!   path and none where a folder on the way to another is.
//!
//! Wire format: one JSON object per line over a Unix socket (Windows: a named pipe) at [`files::socket_path`]. Cap'n Proto and
//! QUIC were considered and rejected: the messages are tiny (a few KB per second) and both sides
//! are on the same machine, so JSON's simplicity and debuggability win.

pub mod build_folder;
mod command;
pub mod files;
mod fnv;
pub mod layout;
mod magnet;
mod names;
mod number_keys;
pub mod platform;
mod refusal;
mod request;
mod settings;
mod snapshot;
pub mod tolerant;
mod torrent;
mod undo;

pub use command::*;
pub use fnv::fnv1a;
pub use magnet::magnet;
pub use names::*;
pub use refusal::*;
pub use request::*;
pub use settings::*;
pub use snapshot::*;
pub use torrent::*;
pub use undo::*;
