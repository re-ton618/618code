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
//! A file goes by its age: each save that names it makes it new again, once a
//! day, and only one that nothing named for days is deleted. So one that a save
//! on disk still names is there, whatever became of the saves since.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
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
/// How long one is taken for new. It is not made new again before that, so it
/// is only deleted that much later.
const NEW: Duration = Duration::from_hours(24);
/// The digits of the hash in its name.
const HASH: usize = 16;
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
            let name = format!("{:x}-{:0HASH$x}", text.len(), hasher.finish());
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
    if age(&file.metadata()?).is_some_and(|age| age < NEW) {
        return Ok(());
    }
    file.set_modified(SystemTime::now())
}

/// None where its time is still to come.
fn age(file: &fs::Metadata) -> Option<Duration> {
    file.modified().ok()?.elapsed().ok()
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
/// there is something to delete. What is no file of the app's stays.
pub(super) fn tidy(save: &str, others: impl FnOnce() -> io::Result<Vec<Vec<u8>>>) {
    let folder = data_dir().map(|data| data.join(FOLDER));
    let Some(files) = folder.and_then(|folder| fs::read_dir(folder).ok()) else {
        return;
    };
    let files = files.flatten().map(|file| file.path());
    let files = files.filter(|path| hash(path).is_some()).collect();
    let mut idle = without_named(files, &[save]);
    idle.retain(|path| {
        let age = fs::symlink_metadata(path).ok().and_then(|of| age(&of));
        age.is_some_and(|age| age >= LEFT_BEHIND + NEW)
    });
    if idle.is_empty() {
        return;
    }
    let gone = match others() {
        Ok(others) => without_named(idle, &others),
        Err(error) => {
            log::warn!("618code: what names long texts cannot be read: {error}");
            return;
        }
    };
    for path in gone {
        if let Err(error) = fs::remove_file(path) {
            log::warn!("618code: a long text stays: {error}");
        }
    }
}

/// Makes those of `files` new again that one of `saves` names, and gives the
/// others. Each save is gone through once, however many files there are: it may
/// have megabytes, and no window is there before this is done.
fn without_named(files: Vec<PathBuf>, saves: &[impl AsRef<[u8]>]) -> Vec<PathBuf> {
    if files.is_empty() {
        return files;
    }
    let named: HashSet<_> = saves.iter().flat_map(|of| hashes(of.as_ref())).collect();
    let is_named = |path: &PathBuf| hash(path).is_some_and(|of| named.contains(of));
    let (named, others): (Vec<_>, _) = files.into_iter().partition(is_named);
    for path in named {
        if let Err(error) = renew(&path) {
            log::warn!("618code: a long text is not made new: {error}");
        }
    }
    others
}

/// What may be the hash in the name of a file, wherever `text` has one. It is
/// looked for in the bytes and not in the texts that were read: a later build
/// may name a file in a place that this one passes over.
fn hashes(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    let after = text.split(|of| *of == b'-').skip(1);
    let digits = after.filter_map(|of| of.get(..HASH));
    digits.filter(|of| of.iter().all(u8::is_ascii_hexdigit))
}

fn hash(file: &Path) -> Option<&[u8]> {
    hashes(file.file_name()?.as_encoded_bytes()).next()
}
