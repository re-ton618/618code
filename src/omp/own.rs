//! What the app has on the disk for the agents it starts: the files it gives
//! them, and a folder with nothing in it for those that have nothing to do with
//! any project.
//!
//! OMP and Pi run code they find where they are started, in `.omp/extensions`
//! say. So what has no folder of its own is never started in one that others can
//! write in, as `/tmp`, nor in the one the app itself was started from.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{fs, io};

use crate::instance::make_private;

/// The app's own folder.
static DATA: OnceLock<PathBuf> = OnceLock::new();

/// All of it goes into `data` from now on, the app's own folder.
pub(crate) fn keep_in(data: &Path) {
    // Every app there is in this process has the same one.
    let _ = DATA.set(data.to_owned());
}

#[cfg(not(test))]
fn data() -> Result<PathBuf, String> {
    let data = DATA.get().cloned();
    data.ok_or_else(|| "The system gives the app no folder for its files.".to_owned())
}

/// One for all tests, which go on side by side: none of them can clear it,
/// nor have it in a folder that goes as it ends.
#[cfg(test)]
fn data() -> Result<PathBuf, String> {
    Ok(std::env::current_dir().unwrap().join("target/618code-own"))
}

/// Where the files are.
pub(super) fn folder() -> Result<PathBuf, String> {
    Ok(data()?.join("voice"))
}

/// Writes the file for nobody but the user to read, and tells where it is.
/// OMP follows the file as it changes, so it changes at once or not at all.
pub(super) fn write(folder: &Path, name: &str, contents: &str) -> Result<String, String> {
    let failed = |error: io::Error| format!("The settings for OMP cannot be written: {error}");
    let at = folder.join(name);
    if fs::read_to_string(&at).is_ok_and(|now| now == contents) {
        return Ok(at.to_string_lossy().into_owned());
    }
    // Two may be at it at once.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let next = folder.join(format!("{name}.{}.{count}", std::process::id()));
    make_private(folder)
        .and_then(|()| private_file(&next, contents))
        .and_then(|()| fs::rename(&next, &at))
        .map_err(failed)?;
    Ok(at.to_string_lossy().into_owned())
}

/// The same among the app's files.
pub(super) fn keep(name: &str, contents: &str) -> Result<String, String> {
    write(&folder()?, name, contents)
}

/// Where a file of this name goes that only the app is to read.
pub(super) fn file(name: &str) -> Result<PathBuf, String> {
    let folder = folder()?;
    made(&folder)?;
    Ok(folder.join(name))
}

/// The folder with nothing in it, which only the user can go in.
pub(crate) fn nowhere() -> Result<PathBuf, String> {
    let folder = data()?.join("nowhere");
    made(&folder)?;
    emptied(&folder).map_err(|error| format!("{} is not empty: {error}", folder.display()))?;
    Ok(folder)
}

fn made(folder: &Path) -> Result<(), String> {
    make_private(folder).map_err(|error| format!("{} cannot be made: {error}", folder.display()))
}

/// Nothing of the app's puts anything there, so what is there is not wanted.
fn emptied(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        log::warn!(
            "618code: {} was where nothing is to be",
            entry.path().display()
        );
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn private_file(at: &Path, contents: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = fs::OpenOptions::new();
    let mut file = options
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(at)?;
    file.write_all(contents.as_bytes())
}

/// Elsewhere what is under the user's folder is the user's alone.
#[cfg(not(unix))]
fn private_file(at: &Path, contents: &str) -> io::Result<()> {
    fs::write(at, contents)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn what_is_where_nothing_is_to_be_goes() {
        let folder = Folder::new("nowhere", &[(".omp/extensions/x.ts", ""), ("a", "")]);
        let elsewhere = Folder::new("nowhere-else", &[("a", "")]);
        std::os::unix::fs::symlink(&*elsewhere, folder.join("link")).unwrap();
        emptied(&folder).unwrap();
        assert_eq!(fs::read_dir(&*folder).unwrap().count(), 0);
        assert!(elsewhere.join("a").exists());
        let mode = fs::metadata(nowhere().unwrap()).unwrap().permissions();
        assert_eq!(mode.mode() & 0o777, 0o700);
    }
}
