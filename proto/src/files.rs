//! All of proto's I/O: where the service keeps its files (the data dir and the names in it),
//! reading a settings file that may be damaged, and the build id of an executable ([`exe_id`]).
//! (The rule that a build from Cargo's folder needs `PHANTOM_DATA_DIR` is [`crate::build_folder`].)
//! The rest of proto is pure data.

use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::tolerant::Decoded;

/// `~/Library/Application Support/Phantom` on macOS, `$XDG_DATA_HOME/phantom` elsewhere.
/// `PHANTOM_DATA_DIR` overrides it, e.g. to run an isolated service for testing.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("PHANTOM_DATA_DIR") {
        return PathBuf::from(dir);
    }
    crate::platform::default_data_dir()
}

/// Where the service listens and clients find it: part of the contract, like the messages.
/// A Unix socket; on Windows a named pipe.
pub fn socket_path() -> PathBuf {
    socket_in(&data_dir())
}

/// [`socket_path`] of the service that keeps its data in `dir`.
pub fn socket_in(dir: &Path) -> PathBuf {
    crate::platform::socket_in(dir)
}

/// Held by the service for its whole life, from before it binds the socket until after it has
/// stopped: while it's held, a service is there, starting, serving or stopping.
pub fn lock_path() -> PathBuf {
    data_dir().join("service.lock")
}

/// The file at `path` as a `T`, as `decode` reads it (usually [`crate::tolerant::decode`]); a file
/// that isn't there is the defaults, none reset. When fields were reset, a copy of the file is
/// kept beside it (`settings.json` → `settings.invalid.json`) and the repaired settings are
/// written over it, so a damaged file is told once. A file that isn't a JSON object resets every
/// field and is repaired to the defaults.
pub fn repair<T: Default + Serialize>(path: &Path, decode: impl FnOnce(&[u8]) -> Decoded<T>) -> io::Result<Decoded<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Decoded { value: T::default(), reset: vec![] }),
        Err(e) => return Err(e),
    };
    let decoded = decode(&bytes);
    if !decoded.reset.is_empty() {
        std::fs::write(invalid_copy(path), &bytes)?;
        std::fs::write(path, serde_json::to_vec_pretty(&decoded.value)?)?;
    }
    Ok(decoded)
}

/// Where the copy of a bad `settings.json` is kept: `settings.invalid.json`.
pub fn invalid_copy(path: &Path) -> PathBuf {
    path.with_extension("invalid.json")
}

/// Identifies the build of the executable a service runs from. The service and its clients ship
/// together, so a client replaces a service whose id isn't that of the `phantom-service` it would
/// start. A Mach-O executable (macOS) has the UUID its linker gave the code (`LC_UUID`), which a
/// signature leaves alone: the app's copy, signed again as it's packaged, is the same build as
/// the one `cargo build` made. An ELF executable (Linux) has the build id its linker wrote
/// (`.note.gnu.build-id`, which `service/build.rs` asks for), a Windows one the id of its debug info: all are read from the headers, a
/// few KB, not the file (#746: hashing a service of hundreds of MB took seconds on a busy
/// machine, longer than a client waits for it to start). Anything else is known by a hash of its
/// bytes, a fat (universal) binary too, whose header lists one Mach-O per architecture rather
/// than load commands.
pub fn exe_id(exe: &Path) -> std::io::Result<String> {
    use std::hash::Hasher;
    use std::io::{Read, Seek};
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let mut file = std::fs::File::open(exe)?;
    let len = file.metadata()?.len();
    if let Some(uuid) = macho_uuid(&mut file, len) {
        return Ok(hex(&uuid));
    }
    file.rewind()?;
    if let Some(id) = elf_build_id(&mut file, len) {
        return Ok(hex(&id));
    }
    if let Some(id) = pe_debug_id(&mut file, len) {
        return Ok(hex(&id));
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut file = std::fs::File::open(exe)?;
    let mut buf = vec![0; 1 << 16];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => hasher.write(&buf[..n]),
        }
    }
    Ok(format!("{:016x}", hasher.finish()))
}

/// The `LC_UUID` of a 64-bit little-endian Mach-O file (what Apple silicon and Intel Macs run),
/// read from its load commands; `None` for any other file, or one without it. `len` is the file's
/// length, which its load commands can't be longer than.
fn macho_uuid(file: &mut impl std::io::Read, len: u64) -> Option<[u8; 16]> {
    const MH_MAGIC_64: u32 = 0xfeed_facf;
    const LC_UUID: u32 = 0x1b;
    let word = |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|w| u32::from_le_bytes(w.try_into().expect("4 bytes")));
    let mut header = [0; 32];
    file.read_exact(&mut header).ok()?;
    if word(&header, 0)? != MH_MAGIC_64 {
        return None;
    }
    let (count, size) = (word(&header, 16)?, word(&header, 20)?);
    if u64::from(size) > len.saturating_sub(header.len() as u64) {
        return None;
    }
    let mut commands = vec![0; size as usize];
    file.read_exact(&mut commands).ok()?;
    let mut at = 0;
    for _ in 0..count {
        let (cmd, len) = (word(&commands, at)?, word(&commands, at + 4)?);
        if cmd == LC_UUID {
            return commands.get(at + 8..at + 24).map(|uuid| uuid.try_into().expect("16 bytes"));
        }
        if len < 8 {
            return None;
        }
        at += len as usize;
    }
    None
}

/// The GNU build id (`NT_GNU_BUILD_ID`) of a 64-bit little-endian ELF file (x86-64 and ARM64
/// Linux), found in its `PT_NOTE` segments; `None` for any other file, or one without it. Reads
/// the program headers and the notes only, each no larger than 64 KB. `len` is the file's length.
fn elf_build_id(file: &mut dyn ReadSeek, len: u64) -> Option<Vec<u8>> {
    const PT_NOTE: u32 = 4;
    const NT_GNU_BUILD_ID: u32 = 3;
    let u64_at = |b: &[u8], at: usize| b.get(at..at + 8).map(|w| u64::from_le_bytes(w.try_into().expect("8 bytes")));
    let header = bytes_at(file, len, 0, 64)?;
    // ELF magic, 64-bit (class 2), little-endian (data 1).
    if header[..4] != *b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        return None;
    }
    let (table, entry, count) = (u64_at(&header, 32)?, u64::from(u16_at(&header, 54)?), u64::from(u16_at(&header, 56)?));
    if entry < 56 {
        return None;
    }
    let headers = bytes_at(file, len, table, entry * count)?;
    for n in 0..count as usize {
        let at = n * entry as usize;
        if u32_at(&headers, at)? != PT_NOTE {
            continue;
        }
        let notes = bytes_at(file, len, u64_at(&headers, at + 8)?, u64_at(&headers, at + 32)?)?;
        let mut at = 0;
        while at + 12 <= notes.len() {
            let (name_len, desc_len, kind) = (u32_at(&notes, at)? as usize, u32_at(&notes, at + 4)? as usize, u32_at(&notes, at + 8)?);
            let name = notes.get(at + 12..at + 12 + name_len)?;
            let desc_at = at + 12 + name_len.div_ceil(4) * 4;
            let desc = notes.get(desc_at..desc_at + desc_len)?;
            if kind == NT_GNU_BUILD_ID && name == b"GNU\0" && !desc.is_empty() {
                return Some(desc.to_vec());
            }
            at = desc_at + desc_len.div_ceil(4) * 4;
        }
    }
    None
}

/// The id the linker gave a 64-bit Windows executable (x86-64 and ARM64): of its debug directory's CodeView entry, the GUID
/// of the debug info made with it, new at every link, and its age, which counts the links that kept the GUID. `None` for any
/// other file, or one without it. Reads the headers and that entry only, each no larger than 64 KB. `len` is the file's length.
fn pe_debug_id(file: &mut dyn ReadSeek, len: u64) -> Option<Vec<u8>> {
    const PE32_PLUS: u16 = 0x20b;
    /// The debug directory's place among the optional header's, 8 bytes each after its first 112.
    const DEBUG: usize = 112 + 6 * 8;
    const CODEVIEW: u32 = 2;
    let dos = bytes_at(file, len, 0, 64)?;
    if dos[..2] != *b"MZ" {
        return None;
    }
    let pe = u64::from(u32_at(&dos, 60)?);
    let coff = bytes_at(file, len, pe, 24)?;
    if coff[..4] != *b"PE\0\0" {
        return None;
    }
    let (sections, optional) = (usize::from(u16_at(&coff, 6)?), u64::from(u16_at(&coff, 20)?));
    let header = bytes_at(file, len, pe + 24, optional)?;
    if u16_at(&header, 0)? != PE32_PLUS {
        return None;
    }
    let (loaded_at, size) = (u32_at(&header, DEBUG)?, u32_at(&header, DEBUG + 4)?);
    // Where that is in the file: in the section loaded around it.
    let table = bytes_at(file, len, pe + 24 + optional, sections as u64 * 40)?;
    let entries = table.chunks(40).find_map(|section| {
        let (from, size, at) = (u32_at(section, 12)?, u32_at(section, 16)?, u32_at(section, 20)?);
        let into = loaded_at.checked_sub(from).filter(|into| *into < size)?;
        Some(u64::from(at) + u64::from(into))
    })?;
    let entries = bytes_at(file, len, entries, u64::from(size))?;
    let codeview = entries.chunks(28).find(|entry| u32_at(entry, 12) == Some(CODEVIEW))?;
    let id = bytes_at(file, len, u64::from(u32_at(codeview, 24)?), 24)?;
    (id[..4] == *b"RSDS").then(|| id[4..].to_vec())
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|w| u16::from_le_bytes(w.try_into().expect("2 bytes")))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|w| u32::from_le_bytes(w.try_into().expect("4 bytes")))
}

/// The `size` bytes at `at` of a file `len` long, if it has them and they're few.
fn bytes_at(file: &mut dyn ReadSeek, len: u64, at: u64, size: u64) -> Option<Vec<u8>> {
    const CAP: u64 = 1 << 16;
    if size > CAP || at.checked_add(size)? > len {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    file.seek(io::SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

trait ReadSeek: std::io::Read + std::io::Seek {}
impl<T: std::io::Read + std::io::Seek> ReadSeek for T {}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde::Deserialize;
    use serde_json::Value;

    use super::*;
    use crate::tolerant::decode;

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
            prop_assert_eq!(repair::<Sample>(&path, |b| decode(b, &INTERNAL)).unwrap(), Decoded { value: Sample::default(), reset: vec![] });
            std::fs::write(&path, serde_json::to_vec(&s).unwrap()).unwrap();
            prop_assert!(repair::<Sample>(&path, |b| decode(b, &INTERNAL)).unwrap().reset.is_empty());
            prop_assert!(!invalid_copy(&path).exists());
            std::fs::write(&path, &garbage).unwrap();
            let d = repair::<Sample>(&path, |b| decode(b, &INTERNAL)).unwrap();
            prop_assert_eq!((d.value, d.reset.len()), (Sample::default(), 3));
            prop_assert_eq!(std::fs::read_to_string(invalid_copy(&path)).unwrap(), garbage);
            prop_assert_eq!(invalid_copy(&path), dir.path().join("settings.invalid.json"));
        }
    }

    /// A Mach-O header with `commands`, each `(cmd, payload)`, then `rest` (a signature, say).
    fn macho(commands: &[(u32, &[u8])], rest: &[u8]) -> Vec<u8> {
        let mut listed = Vec::new();
        for (cmd, payload) in commands {
            listed.extend(cmd.to_le_bytes());
            listed.extend((8 + payload.len() as u32).to_le_bytes());
            listed.extend(*payload);
        }
        let mut file = Vec::new();
        for word in [0xfeed_facf, 0x0100_000c, 0, 2, commands.len() as u32, listed.len() as u32, 0, 0u32] {
            file.extend(word.to_le_bytes());
        }
        file.extend(listed);
        file.extend(rest);
        file
    }

    /// The app's copy of a build is signed again, which changes its bytes but not the UUID its
    /// linker gave it: it's the same build. Another UUID is another build.
    #[test]
    fn a_mach_o_is_known_by_its_uuid_not_its_signature() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: Vec<u8>| {
            std::fs::write(dir.path().join(name), bytes).unwrap();
            exe_id(&dir.path().join(name)).unwrap()
        };
        let segment: &[u8] = &[0; 64];
        let built = write("built", macho(&[(0x19, segment), (0x1b, &[7; 16])], b"linker's signature"));
        let signed = write("signed", macho(&[(0x19, segment), (0x1b, &[7; 16])], b"codesign's signature, longer"));
        assert_eq!(built, signed);
        assert_eq!(built, "07".repeat(16));
        assert_ne!(built, write("other", macho(&[(0x19, segment), (0x1b, &[8; 16])], b"linker's signature")));
        let without = macho(&[(0x19, segment)], b"x");
        assert_ne!(
            write("no uuid", without.clone()),
            write("no uuid, other bytes", [without, b"y".to_vec()].concat()),
            "known by its bytes"
        );
    }

    /// A 64-bit little-endian ELF file of `code` bytes after its headers, with a program header
    /// for a load segment and one for notes: a `GNU` build id `id` if given, after another note.
    fn elf(id: Option<&[u8]>, code: usize) -> Vec<u8> {
        let note = |name: &[u8], kind: u32, desc: &[u8]| {
            let mut note = Vec::new();
            for word in [name.len() as u32, desc.len() as u32, kind] {
                note.extend(word.to_le_bytes());
            }
            for part in [name, desc] {
                note.extend(part);
                note.resize(note.len().next_multiple_of(4), 0);
            }
            note
        };
        let mut notes = note(b"GNU\0", 1, &[3, 0, 0, 0]);
        if let Some(id) = id {
            notes.extend(note(b"GNU\0", 3, id));
        }
        let note_at = 64 + 2 * 56;
        let mut file = vec![0; 64];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        file[32..40].copy_from_slice(&64u64.to_le_bytes());
        file[54..56].copy_from_slice(&56u16.to_le_bytes());
        file[56..58].copy_from_slice(&2u16.to_le_bytes());
        for (kind, at, size) in [(1u32, 0, 64), (4, note_at, notes.len())] {
            let mut header = vec![0; 56];
            header[..4].copy_from_slice(&kind.to_le_bytes());
            header[8..16].copy_from_slice(&(at as u64).to_le_bytes());
            header[32..40].copy_from_slice(&(size as u64).to_le_bytes());
            file.extend(header);
        }
        file.extend(notes);
        file.extend(std::iter::repeat_n(0xab, code));
        file
    }

    /// The linker's build id names the build: the same one in files that differ after the
    /// headers (a strip, a patch), another in files that don't.
    #[test]
    fn an_elf_is_known_by_its_build_id_not_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: Vec<u8>| {
            std::fs::write(dir.path().join(name), bytes).unwrap();
            exe_id(&dir.path().join(name)).unwrap()
        };
        let built = write("built", elf(Some(&[0x5a; 20]), 100));
        assert_eq!(built, "5a".repeat(20));
        assert_eq!(built, write("stripped", elf(Some(&[0x5a; 20]), 10)));
        let other = write("other", elf(Some(&[0x5b; 20]), 100));
        assert_ne!(built, other, "another build id is another build");
        let without = elf(None, 100);
        assert_ne!(write("none", without.clone()), write("none, other bytes", [without, vec![1]].concat()), "without one, by its bytes");
    }

    /// A 64-bit Windows executable of `code` bytes after its headers, with one section and a debug directory in it: a CodeView
    /// entry of `id` if given, after another entry.
    fn pe(id: Option<&[u8; 20]>, code: usize) -> Vec<u8> {
        const HEADERS: usize = 0x200;
        const LOADED_AT: u32 = 0x1000;
        let mut file = vec![0; HEADERS];
        let mut put = |at: usize, bytes: &[u8]| file[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, b"MZ");
        put(60, &0x80u32.to_le_bytes());
        put(0x80, b"PE\0\0");
        put(0x80 + 6, &1u16.to_le_bytes());
        put(0x80 + 20, &240u16.to_le_bytes());
        let header = 0x80 + 24;
        put(header, &0x20bu16.to_le_bytes());
        put(header + 112 + 48, &(LOADED_AT + 8).to_le_bytes());
        put(header + 112 + 52, &(2 * 28u32).to_le_bytes());
        for (at, word) in [(8, 0x200), (12, LOADED_AT), (16, 0x200), (20, HEADERS as u32)] {
            put(header + 240 + at, &u32::to_le_bytes(word));
        }
        let mut section = vec![0; 0x200];
        let mut put = |at: usize, bytes: &[u8]| section[at..at + bytes.len()].copy_from_slice(bytes);
        put(8 + 12, &12u32.to_le_bytes());
        if let Some(id) = id {
            put(8 + 28 + 12, &2u32.to_le_bytes());
            put(8 + 28 + 24, &(HEADERS as u32 + 0x100).to_le_bytes());
            put(0x100, b"RSDS");
            put(0x104, id);
        }
        file.extend(section);
        file.extend(std::iter::repeat_n(0xab, code));
        file
    }

    /// The linker's id names the build: the same in a copy signed since, another at another link.
    #[test]
    fn a_windows_executable_is_known_by_its_debug_id_not_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, bytes: Vec<u8>| {
            std::fs::write(dir.path().join(name), bytes).unwrap();
            exe_id(&dir.path().join(name)).unwrap()
        };
        let built = write("built", pe(Some(&[0x5a; 20]), 100));
        assert_eq!(built, "5a".repeat(20));
        assert_eq!(built, write("signed", pe(Some(&[0x5a; 20]), 300)));
        assert_ne!(built, write("other", pe(Some(&[0x5b; 20]), 100)));
        let without = pe(None, 100);
        assert_ne!(write("none", without.clone()), write("none, other bytes", [without, vec![1]].concat()), "without one, by its bytes");
    }

    #[test]
    fn a_debug_id_is_read_from_the_headers_not_the_whole_file() {
        let file = pe(Some(&[9; 20]), 8 << 20);
        let len = file.len() as u64;
        let mut reader = Counting(std::io::Cursor::new(file), 0);
        assert_eq!(pe_debug_id(&mut reader, len), Some(vec![9; 20]));
        assert!(reader.1 < 1024, "read {} bytes of {len}", reader.1);
    }

    #[test]
    fn a_damaged_windows_executable_has_no_id_and_no_panic() {
        let whole = pe(Some(&[9; 20]), 0);
        for cut in 0..whole.len() {
            let _ = pe_debug_id(&mut std::io::Cursor::new(&whole[..cut]), cut as u64);
        }
        for at in 0..whole.len() {
            let mut bent = whole.clone();
            bent[at] = 0xff;
            let _ = pe_debug_id(&mut std::io::Cursor::new(&bent), bent.len() as u64);
        }
    }

    /// A reader that counts the bytes it hands out.
    struct Counting<R>(R, usize);

    impl<R: std::io::Read> std::io::Read for Counting<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            self.1 += n;
            Ok(n)
        }
    }

    impl<R: std::io::Seek> std::io::Seek for Counting<R> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(to)
        }
    }

    /// The point of it (#746): a service of hundreds of MB is known from its headers.
    #[test]
    fn an_elf_build_id_is_read_from_the_headers_not_the_whole_file() {
        let file = elf(Some(&[9; 20]), 8 << 20);
        let len = file.len() as u64;
        let mut reader = Counting(std::io::Cursor::new(file), 0);
        assert_eq!(elf_build_id(&mut reader, len), Some(vec![9; 20]));
        assert!(reader.1 < 1024, "read {} bytes of {len}", reader.1);
    }

    #[test]
    fn a_damaged_elf_has_no_build_id_and_no_panic() {
        let whole = elf(Some(&[9; 20]), 0);
        for cut in 0..whole.len() {
            let part = &whole[..cut];
            let _ = elf_build_id(&mut std::io::Cursor::new(part), cut as u64);
        }
        for at in 0..whole.len() {
            let mut bent = whole.clone();
            bent[at] = 0xff;
            let _ = elf_build_id(&mut std::io::Cursor::new(&bent), bent.len() as u64);
        }
        assert_eq!(elf_build_id(&mut std::io::Cursor::new(b"not an elf at all".repeat(10)), 170), None);
    }

    /// What `scripts/package-mac.sh` does to the service: an ad hoc signature over the one the
    /// linker made. The build's id stays.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_executable_signed_again_keeps_its_build_id() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let copy = dir.path().join("signed");
        std::fs::copy(&exe, &copy).unwrap();
        let status =
            std::process::Command::new("codesign").args(["--force", "--sign", "-", "--identifier", "another"]).arg(&copy).status().unwrap();
        assert!(status.success());
        assert_ne!(std::fs::read(&exe).unwrap(), std::fs::read(&copy).unwrap(), "signed again, its bytes changed");
        assert_eq!(exe_id(&exe).unwrap(), exe_id(&copy).unwrap());
    }

    #[test]
    fn exe_id_follows_the_bytes_not_the_path() {
        let dir = std::env::temp_dir().join(format!("phantom-exe-id-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(dir.join(name), bytes).unwrap();
            exe_id(&dir.join(name)).unwrap()
        };
        assert_eq!(write("a", b"same"), write("b", b"same"));
        assert_ne!(write("a", b"same"), write("c", b"other"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "timing of a release service, run by hand"]
    fn exe_id_of_the_release_service_is_quick() {
        let start = std::time::Instant::now();
        exe_id(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/release/phantom-service")).unwrap();
        println!("exe_id: {:?}", start.elapsed());
    }
}
