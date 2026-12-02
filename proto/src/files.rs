//! All of proto's I/O: where the service keeps its files (the data dir and the names in it) and
//! reading a settings file that may be damaged. The rest of proto is pure data.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::tolerant::{Decoded, decode};

/// `~/Library/Application Support/Phantom` on macOS, `$XDG_DATA_HOME/phantom` elsewhere.
/// `PHANTOM_DATA_DIR` overrides it, e.g. to run an isolated service for testing.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PHANTOM_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"));
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/Phantom");
    }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("phantom")
}

/// Where the service listens and clients find it: part of the contract, like the messages.
pub fn socket_path() -> PathBuf {
    data_dir().join("service.sock")
}

/// Held by the service for its whole life, from before it binds the socket until after it has
/// stopped: while it's held, a service is there, starting, serving or stopping.
pub fn lock_path() -> PathBuf {
    data_dir().join("service.lock")
}

/// The file at `path` as a `T`; a file that isn't there is the defaults. When fields were reset,
/// a copy of the file is kept beside it (`settings.json` → `settings.invalid.json`) before the
/// caller writes the repaired settings over it.
pub fn load<T: Default + Serialize + DeserializeOwned>(path: &Path, internal: &[&str]) -> io::Result<Decoded<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Decoded { value: T::default(), reset: vec![] }),
        Err(e) => return Err(e),
    };
    let decoded = decode(&bytes, internal);
    if !decoded.reset.is_empty() {
        std::fs::write(invalid_copy(path), &bytes)?;
    }
    Ok(decoded)
}

/// Where the copy of a bad `settings.json` is kept: `settings.invalid.json`.
pub fn invalid_copy(path: &Path) -> PathBuf {
    path.with_extension("invalid.json")
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde::Deserialize;
    use serde_json::Value;

    use super::*;

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(default)]
    struct Sample {
        port: u16,
        upnp: bool,
        name: String,
        folder: Option<String>,
    }

    impl Default for Sample {
        fn default() -> Self {
            Self { port: 7, upnp: true, name: "x".into(), folder: None }
        }
    }

    const INTERNAL: [&str; 1] = ["name"];

    fn sample() -> impl Strategy<Value = Sample> {
        (any::<u16>(), any::<bool>(), ".*", proptest::option::of(".*")).prop_map(|(port, upnp, name, folder)| Sample {
            port,
            upnp,
            name,
            folder,
        })
    }

    proptest! {
        #[test]
        fn a_bad_file_is_kept_as_it_was_and_a_good_one_isnt_copied(
            s in sample(),
            garbage in "[^{]*".prop_filter("not json", |g| serde_json::from_str::<Value>(g).is_err()),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");
            prop_assert_eq!(load::<Sample>(&path, &INTERNAL).unwrap(), Decoded { value: Sample::default(), reset: vec![] });
            std::fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
            prop_assert!(load::<Sample>(&path, &INTERNAL).unwrap().reset.is_empty());
            prop_assert!(!invalid_copy(&path).exists());
            std::fs::write(&path, &garbage).unwrap();
            let d = load::<Sample>(&path, &INTERNAL).unwrap();
            prop_assert_eq!((d.value, d.reset.len()), (Sample::default(), 3));
            prop_assert_eq!(std::fs::read_to_string(invalid_copy(&path)).unwrap(), garbage);
            prop_assert_eq!(invalid_copy(&path), dir.path().join("settings.invalid.json"));
        }
    }
}
