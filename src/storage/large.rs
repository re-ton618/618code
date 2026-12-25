//! Texts too long for the app's storage, which has room for 5 MB of all there
//! is and refuses what does not fit: a log that waits in a message box would
//! keep everything else from being kept. Each has a file of its own in the
//! app's data folder, called after what is in it, so it is written once. In the
//! save the name of that stands in its place.
//!
//! They are written as the save is, on the UI's thread: it must not name one
//! that is not there yet, and the app may be about to end.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::{fs, io};

use nsh_core::element::data_dir;

use crate::files::NOWHERE;
use crate::model::saved::Work;

/// The most, in bytes, that stands in the save itself.
const MOST: usize = 16 * 1024;
/// What is before the name of a file. It is a text like any other, so what
/// knows of no files can read the save too; and none that a user writes, by its
/// first letter, which stands for nothing.
const IN_FILE: &str = "\u{f618}long text ";
const FOLDER: &str = "texts";

fn folder() -> Option<PathBuf> {
    data_dir().map(|data| data.join(FOLDER))
}

/// Puts the long texts of `work` in files, and gives why one could not be.
pub(super) fn put_away(work: &mut Work) -> Result<(), String> {
    let mut kept = Ok(());
    let folder = folder();
    work.change_texts(|text| {
        if text.len() <= MOST {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let name = format!("{:x}-{:016x}", text.len(), hasher.finish());
        let written = match &folder {
            Some(folder) => write(folder, &name, text).map_err(|error| error.to_string()),
            None => Err(NOWHERE.to_string()),
        };
        if written.is_err() {
            kept = written;
        }
        Some(format!("{IN_FILE}{name}"))
    });
    kept
}

fn write(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    let path = folder.join(name);
    if fs::metadata(&path).is_ok_and(|of| of.len() == text.len() as u64) {
        return Ok(());
    }
    fs::create_dir_all(folder)?;
    // Whole or not at all, whenever the app ends.
    let part = path.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(part, path)
}

/// Gets them back. Where a file is gone nothing stands in its place.
pub(super) fn fetch(work: &mut Work) {
    let folder = folder();
    work.change_texts(|text| {
        let name = text.strip_prefix(IN_FILE)?;
        let is_one = name.chars().all(|of| of.is_ascii_hexdigit() || of == '-');
        let folder = folder.as_ref().filter(|_| is_one);
        let read = folder.map(|folder| fs::read_to_string(folder.join(name)));
        let read = read.unwrap_or_else(|| Err(io::ErrorKind::NotFound.into()));
        Some(read.unwrap_or_else(|error| {
            log::warn!("618code: a long text is lost: {error}");
            String::new()
        }))
    });
}

/// Deletes the files that neither `save` nor one of the `others` names. Those
/// are only asked for where there is something to delete.
pub(super) fn tidy(save: &str, others: impl FnOnce() -> Vec<String>) {
    let Some(files) = folder().and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let named = |file: &fs::DirEntry, save: &str| {
        let name = file.file_name();
        name.to_str().is_some_and(|name| save.contains(name))
    };
    let mut idle: Vec<_> = files.flatten().filter(|file| !named(file, save)).collect();
    if idle.is_empty() {
        return;
    }
    for save in others() {
        idle.retain(|file| !named(file, &save));
    }
    for file in idle {
        if let Err(error) = fs::remove_file(file.path()) {
            log::warn!("618code: a long text stays: {error}");
        }
    }
}
