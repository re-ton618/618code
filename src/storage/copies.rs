//! Copies of saves that lose something as they are written over, as this build
//! could not read all of them: for the build that can, or for who looks after
//! them by hand. Each is a file of its own in the app's data folder, by the key
//! it was kept under and when that was seen, and none is ever written over.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use nsh_core::prelude::data_dir;
use nsh_core::time::unix_ms;

const FOLDER: &str = "unread";
/// How many there are of a key: the last ones.
const MOST: usize = 10;
/// Where NSH puts a storage that it cannot read.
const SET_ASIDE: [&str; 2] = ["storage.json.corrupt", "storage.log.corrupt"];

/// Copies what stands under `key`.
pub(super) fn add(key: &str, contents: &str) {
    let Some(data) = data_dir() else {
        return;
    };
    match add_in(&data.join(FOLDER), key, contents) {
        Ok(()) => log::warn!("618code: {key} is not read whole, and is copied to {FOLDER}"),
        Err(error) => log::error!("618code: {key} could not be copied: {error}"),
    }
}

fn add_in(folder: &Path, key: &str, contents: &str) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut all = Vec::new();
    for file in fs::read_dir(folder)? {
        let path = file?.path();
        all.extend(time(&path, key).map(|at| (at, path)));
    }
    all.sort();
    let last = all.last();
    // The app was started once more, and saved nothing since.
    if last.is_some_and(|(_, path)| fs::read(path).is_ok_and(|of| of == contents.as_bytes())) {
        return Ok(());
    }
    let now = unix_ms() as u64;
    let at = last.map_or(now, |(last, _)| now.max(last + 1));
    let path = folder.join(format!("{key}.{at}.json"));
    let mut file = File::options().write(true).create_new(true).open(path)?;
    file.write_all(contents.as_bytes())?;
    // The save is about to go.
    file.sync_all()?;
    let many = (all.len() + 1).saturating_sub(MOST);
    for (_, path) in &all[..many] {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// When the copy at `path` was made, if it is one of `key`.
fn time(path: &Path, key: &str) -> Option<u64> {
    let name = path.file_name()?.to_str()?;
    let at = name.strip_prefix(key)?.strip_prefix('.')?;
    at.strip_suffix(".json")?.parse().ok()
}

/// What is in all of them, and in what NSH set aside.
pub(super) fn all() -> io::Result<Vec<Vec<u8>>> {
    let Some(data) = data_dir() else {
        return Ok(Vec::new());
    };
    let copies = match fs::read_dir(data.join(FOLDER)) {
        Ok(files) => files
            .map(|file| Ok(file?.path()))
            .collect::<io::Result<Vec<PathBuf>>>()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    let aside = SET_ASIDE.map(|name| data.join(name));
    let aside = aside.into_iter().filter(|path| path.exists());
    copies.into_iter().chain(aside).map(fs::read).collect()
}
