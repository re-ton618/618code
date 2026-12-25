//! Texts too long for the app's storage, which has room for 5 MB of all there
//! is and refuses what does not fit: a log that waits in a message box would
//! keep everything else from being kept. Each that stays as it is, a paste or
//! what was sent, has a file of its own in the app's data folder, called after
//! what is in it. In the save the name of that stands in its place
//! ([`IN_FILE`]).
//!
//! They are written as the save is, on the UI's thread: it must not name one
//! that is not there yet, and the app may be about to end.
//!
//! A file goes by its age: each save that names it makes it new again, and only
//! one that nothing named for days is deleted. So one that a save on disk still
//! names is there, whatever became of the saves since.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::time::{Duration, SystemTime};
use std::{fs, io};

use nsh_core::element::data_dir;

use crate::files::NOWHERE;
use crate::model::pasted::IN_FILE;
use crate::model::saved::{Text, Work};

/// The most, in bytes, that stands in the save itself: of what stays as it is,
/// and of what changes with each key, which would make a file each time.
const MOST: usize = 16 * 1024;
const MOST_TYPED: usize = 1024 * 1024;
/// How long a file is there that nothing names.
const LEFT_BEHIND: Duration = Duration::from_hours(7 * 24);
const FOLDER: &str = "texts";

/// Puts the long texts of `work` in files, and gives why one could not be.
pub(super) fn put_away(work: &mut Work) -> Result<(), String> {
    let mut kept = Ok(());
    work.change_texts(|kind, text| match kind {
        Text::Typed if text.len() > MOST_TYPED => {
            kept = Err("It is over 1 MB.".to_owned());
            Some(String::new())
        }
        Text::Still if text.len() > MOST => {
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            let name = format!("{:x}-{:016x}", text.len(), hasher.finish());
            let written = match data_dir() {
                Some(data) => write(&data.join(FOLDER), &name, text).map_err(|of| of.to_string()),
                None => Err(NOWHERE.to_string()),
            };
            if written.is_err() {
                kept = written;
            }
            Some(format!("{IN_FILE}{name}"))
        }
        _ => None,
    });
    kept
}

fn write(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    let path = folder.join(name);
    let is_there = fs::metadata(&path).is_ok_and(|of| of.len() == text.len() as u64);
    if is_there && renew(&path).is_ok() {
        return Ok(());
    }
    fs::create_dir_all(folder)?;
    // Whole or not at all, whenever the app ends.
    let part = path.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(part, path)
}

/// Something names it now.
fn renew(path: &Path) -> io::Result<()> {
    let file = fs::File::options().write(true).open(path)?;
    file.set_modified(SystemTime::now())
}

/// Gets them back. One that cannot be read now keeps its name: it may be the
/// next time.
pub(super) fn fetch(work: &mut Work) {
    work.change_texts(|_, text| {
        let name = text.strip_prefix(IN_FILE)?;
        let is_one = name.chars().all(|of| of.is_ascii_hexdigit() || of == '-');
        let path = data_dir().filter(|_| is_one)?.join(FOLDER).join(name);
        fs::read_to_string(path)
            .inspect_err(|error| log::warn!("618code: a long text cannot be read: {error}"))
            .ok()
    });
}

/// Deletes the files that nothing named for days: not `save`, which was read
/// whole, nor what else there is on disk of the saves, which is only read where
/// there is something to delete.
pub(super) fn tidy(save: &str, others: impl FnOnce() -> io::Result<Vec<Vec<u8>>>) {
    let folder = data_dir().map(|data| data.join(FOLDER));
    let Some(files) = folder.and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let is_old = |file: &fs::DirEntry| {
        let changed = file.metadata().and_then(|of| of.modified());
        changed.is_ok_and(|at| at.elapsed().is_ok_and(|since| since >= LEFT_BEHIND))
    };
    let (named, idle): (Vec<_>, Vec<_>) = files
        .flatten()
        .partition(|file| names(save.as_bytes(), file));
    let idle: Vec<_> = idle.into_iter().filter(is_old).collect();
    let (more, gone) = if idle.is_empty() {
        (Vec::new(), idle)
    } else {
        match others() {
            Ok(others) => idle
                .into_iter()
                .partition(|file| others.iter().any(|save| names(save, file))),
            Err(error) => {
                log::warn!("618code: what names long texts cannot be read: {error}");
                return;
            }
        }
    };
    for file in named.into_iter().chain(more) {
        if let Err(error) = renew(&file.path()) {
            log::warn!("618code: a long text is not made new: {error}");
        }
    }
    for file in gone {
        if let Err(error) = fs::remove_file(file.path()) {
            log::warn!("618code: a long text stays: {error}");
        }
    }
}

fn names(save: &[u8], file: &fs::DirEntry) -> bool {
    let name = file.file_name();
    let name = name.as_encoded_bytes();
    save.windows(name.len()).any(|of| of == name)
}
