//! Where a torrent's files go on a drive that can't hold the names they have (#1157): two it takes for
//! one, or one it has no place for (too long, a character). [`fit`] decides from what the [`Drive`] says: a
//! pure function, asked wherever files get a new place (an add, a Move, a Rename, a Place).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use proto::{FileName, FilePath};

use super::inside::joined;
use super::store::{FileOf, Record};
use super::{drives, files};
use crate::platform::{self, Names};

/// What a drive says of names.
pub trait Drive {
    /// The one spelling of all the names it takes for `name`.
    fn key(&self, name: &str) -> String;

    /// Whether it can hold a file at `path`, inside the destination.
    fn takes(&self, path: &Path) -> bool;
}

/// A file's path as the torrent has it, only to be shown, and as it's saved, each inside the torrent's own folder; or the torrent's
/// own name.
pub type Renamed = (PathBuf, PathBuf);

/// [`fit`] on the drive of `record`'s destination, asked on its own thread: by what holds on any drive here while it's out
/// of reach, or doesn't answer ([`Names::unasked`]).
pub fn fit_to_its_drive(record: &mut Record, stay: BTreeSet<usize>) -> Result<Vec<Renamed>> {
    let mut fitted = record.clone();
    let stays = stay.clone();
    let found = drives::ask(&record.destination, move || {
        if files::reachable(&fitted.destination).is_some() {
            return None;
        }
        let drive = Asked { names: Names::of(&fitted.destination), destination: fitted.destination.to_path_buf() };
        Some(fit(&mut fitted, &stays, &drive).map(|renamed| (renamed, fitted)))
    });
    let Ok(Some(found)) = found else {
        let Some(names) = Names::unasked() else { return Ok(Vec::new()) };
        let destination = record.destination.to_path_buf();
        return fit(record, &stay, &Asked { names, destination });
    };
    let (renamed, fitted) = found?;
    (record.on_disk, record.layout) = (fitted.on_disk, fitted.layout);
    Ok(renamed)
}

/// Places each of `record`'s files that doesn't fit on `drive` at the nearest path that does: a name it has no
/// place for (cut, `_` for a character, `_` after a device's), or one that meets a file before it (numbered). The rest
/// stay, as do those of `stay`, which are there already. An error if there's none for one of them.
pub fn fit(record: &mut Record, stay: &BTreeSet<usize>, drive: &impl Drive) -> Result<Vec<Renamed>> {
    let (Some(info), Some(mut own)) = (record.info.clone(), record.disk_name()) else { return Ok(Vec::new()) };
    let mut renamed = Vec::new();
    // As its info has it, which its place may not (`a:b` on Windows); one of several parts is only its place.
    let called = info.called(record.name.as_deref()).filter(|name| record.on_disk.is_none() && !name.contains(std::path::is_separator));
    let name = called.map_or_else(|| own.clone(), str::to_owned);
    if stay.is_empty() && !drive.takes(name.as_ref()) {
        own = nearest(&name, drive, |_| true).with_context(|| format!("its drive takes no name near its own, {name}"))?;
        renamed.push((name.into(), own.clone().into()));
        record.on_disk = Some(own.clone());
    }
    if info.is_file {
        return Ok(renamed);
    }
    // One its files already stay in is as it is, and says nothing of them.
    let own = if drive.takes(own.as_ref()) { PathBuf::from(own) } else { PathBuf::new() };
    let mut taken = Taken::default();
    let mut unfit = Vec::new();
    let names = |(i, f): (usize, &FileOf)| {
        (i, record.layout.get(&i).map_or_else(|| f.names.clone(), |path| path.parts().map(str::to_owned).collect()))
    };
    // Padding is never written.
    let files = info.files.iter().enumerate().filter(|(_, f)| !f.padding).map(names);
    let (staying, moving): (Vec<(usize, Vec<String>)>, Vec<_>) = files.partition(|(i, _)| stay.contains(i));
    let stays = staying.len();
    for (n, (i, names)) in staying.into_iter().chain(moving).enumerate() {
        let path = joined(&names);
        // Each name as it is, and one the drive takes there.
        let fits = || path.as_os_str() == names.join(std::path::MAIN_SEPARATOR_STR).as_str() && drive.takes(&own.join(&path));
        let key = key(&path, drive);
        match n < stays || fits() && !taken.meets(&key) {
            true => taken.take(key),
            false => unfit.push((i, names)),
        }
    }
    for (i, names) in unfit {
        // With its folders too long a path: in the torrent's own folder, then.
        let alone = &names[names.len().saturating_sub(1)..];
        let placed = [&names[..], alone].into_iter().find_map(|names| taken.place(names, drive).filter(|at| drive.takes(&own.join(at))));
        let was = PathBuf::from(names.join(std::path::MAIN_SEPARATOR_STR));
        let placed = placed.and_then(|at| Some((FilePath::of(&at).ok()?, at)));
        let (placed, at) = placed.with_context(|| format!("its drive has no name left near its file {}", was.display()))?;
        taken.take(key(&at, drive));
        record.layout.insert(i, placed);
        renamed.push((was, at));
    }
    Ok(renamed)
}

/// Each part of `path` as `drive` compares it.
fn key(path: &Path, drive: &impl Drive) -> Vec<String> {
    path.iter().map(|part| drive.key(&part.to_string_lossy())).collect()
}

/// The paths files have, by [`key`].
#[derive(Default)]
struct Taken {
    files: BTreeSet<Vec<String>>,
    /// Those on the way to them.
    folders: BTreeSet<Vec<String>>,
}

impl Taken {
    /// Whether a file at `key` meets another: one is there, or on its way, or goes through it.
    fn meets(&self, key: &[String]) -> bool {
        self.folders.contains(key) || (1..=key.len()).any(|n| self.files.contains(&key[..n]))
    }

    fn take(&mut self, key: Vec<String>) {
        self.folders.extend((1..key.len()).map(|n| key[..n].to_vec()));
        self.files.insert(key);
    }

    /// The path nearest to `names` whose every name `drive` takes, and where a file meets none.
    fn place(&self, names: &[String], drive: &impl Drive) -> Option<PathBuf> {
        let mut at = PathBuf::new();
        for (n, part) in names.iter().enumerate() {
            let free = |name: &str| {
                let key = key(&at.join(name), drive);
                if n + 1 < names.len() { !self.files.contains(&key) } else { !self.meets(&key) }
            };
            at.push(nearest(part, drive, free)?);
        }
        Some(at)
    }
}

/// The name nearest to `name` that `drive` takes and is `free`: itself, else with `_` for each character there's
/// no place for and after one it takes for a device's (`CON_.txt`), cut before its extension as far as it takes, and numbered (` (2)`…).
fn nearest(name: &str, drive: &impl Drive, free: impl Fn(&str) -> bool) -> Option<String> {
    let taken = |name: &str| FileName::new(name).is_ok() && drive.takes(name.as_ref());
    let plain = |c: char| if c != ':' && drive.takes(format!("_{c}_").as_ref()) { c } else { '_' };
    let mut name: String = name.chars().map(plain).collect();
    // A device's name, whatever follows its first dot: refused alone, and taken with one more letter.
    let device = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_owned();
    if !drive.takes(device.as_ref()) && drive.takes(format!("{device}_").as_ref()) {
        name.insert(device.len(), '_');
    }
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 && (2..=EXTENSION).contains(&(name.len() - dot)) && drive.takes(format!("_{}", &name[dot..]).as_ref()) => {
            name.split_at(dot)
        }
        _ => (name.as_str(), ""),
    };
    (1..=FileName::MAX_NUMBER).find_map(|n| {
        let number = if n > 1 { format!(" ({n})") } else { String::new() };
        let ends = stem.char_indices().map(|(at, c)| at + c.len_utf8()).rev();
        let mut cut = ends.map(|end| match end == stem.len() {
            true => format!("{stem}{number}{extension}"),
            false => format!("{}{number}{extension}", stem[..end].trim_end()),
        });
        cut.find(|name| taken(name)).filter(|name| free(name))
    })
}

/// The longest ending kept as an extension, with its dot: more is a name with a dot in it.
const EXTENSION: usize = 16;

/// The drive a destination is on.
struct Asked {
    destination: PathBuf,
    names: Names,
}

impl Drive for Asked {
    fn key(&self, name: &str) -> String {
        self.names.key(name.as_ref())
    }

    /// The drive itself is asked only about what some drive has no room for.
    fn takes(&self, path: &Path) -> bool {
        let long = |path: &Path, most: usize| path.as_os_str().len() > most && !platform::takes_length(&self.destination.join(path));
        let each = path.iter().all(|part| self.names.has_characters_for(&part.to_string_lossy()) && !long(part.as_ref(), 80));
        each && !long(path, 400)
    }
}

#[cfg(test)]
mod tests;
