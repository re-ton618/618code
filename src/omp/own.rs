//! What the app has on the disk for the agents it starts: the files it gives
//! them, and a folder with nothing in it for those that have nothing to do with
//! any project.
//!
//! OMP and Pi run code they find where they are started, in `.omp/extensions`
//! say. So what has no folder of its own is never started in one that others can
//! write in, as `/tmp`, nor in the one the app itself was started from.

#[cfg(target_os = "linux")]
use std::collections::{BTreeMap, btree_map::Entry};
#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(target_os = "linux")]
use std::sync::{Mutex, PoisonError};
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
fn folder() -> Result<PathBuf, String> {
    Ok(data()?.join("voice"))
}

/// Settings that OMP is started with, and where it finds them.
///
/// It reads them again while it runs, and an agent that may edit without asking
/// could write itself a yes there. So on Linux they are in no folder, where
/// anything can be moved out of the way, but in the memory of the app: a file
/// that nobody can write in, and that is there as long as the app is.
#[cfg(target_os = "linux")]
pub(super) fn settings(name: &str, contents: &str) -> Result<String, String> {
    use std::os::fd::AsRawFd;
    // None of them is let go of: another file would come to be at its place.
    static HELD: Mutex<BTreeMap<String, File>> = Mutex::new(BTreeMap::new());
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let file = match held.entry(contents.to_owned()) {
        Entry::Occupied(held) => held.into_mut(),
        Entry::Vacant(place) => place.insert(sealed(name, contents).map_err(unwritten)?),
    };
    Ok(format!(
        "/proc/{}/fd/{}",
        std::process::id(),
        file.as_raw_fd()
    ))
}

/// The same where the system has no such files. Others have a place of their own
/// there too: what a process reads again is what it was started with.
#[cfg(not(target_os = "linux"))]
pub(super) fn settings(name: &str, contents: &str) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mark = crate::format::in_digits(&Sha256::digest(contents)[..8]);
    keep(&format!("{mark}-{name}"), contents)
}

#[cfg(target_os = "linux")]
fn sealed(name: &str, contents: &str) -> io::Result<File> {
    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};
    let flags = MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING;
    let mut file = File::from(memfd_create(name, flags)?);
    file.write_all(contents.as_bytes())?;
    let seals = SealFlags::WRITE | SealFlags::GROW | SealFlags::SHRINK | SealFlags::SEAL;
    fcntl_add_seals(&file, seals)?;
    Ok(file)
}

/// Keeps one of the app's files that nobody is to write, and tells where it is.
pub(super) fn keep(name: &str, contents: &str) -> Result<String, String> {
    put(&folder()?, name, contents, LOCKED)
}

/// Writes a file that OMP may write in too, and tells where it is.
pub(super) fn write(folder: &Path, name: &str, contents: &str) -> Result<String, String> {
    put(folder, name, contents, OPEN)
}

/// Writes a file for nobody but the user to read. It changes at once or not at
/// all.
fn put(folder: &Path, name: &str, contents: &str, mode: u32) -> Result<String, String> {
    let at = folder.join(name);
    let is_kept = || has(&at, mode) && fs::read_to_string(&at).is_ok_and(|now| now == contents);
    if !is_kept() {
        // Two may be at it at once.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let next = folder.join(format!("{name}.{}.{count}", std::process::id()));
        let put = make_private(folder)
            .and_then(|()| private_file(&next, contents, mode))
            .and_then(|()| fs::rename(&next, &at));
        if let Err(error) = put {
            // Windows may refuse the second of two that keep the same.
            let _ = fs::remove_file(&next);
            if !is_kept() {
                return Err(unwritten(error));
            }
        }
    }
    Ok(at.to_string_lossy().into_owned())
}

fn unwritten(error: io::Error) -> String {
    format!("The settings for OMP cannot be written: {error}")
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

/// What the user may do with a file, as Unix has it.
const LOCKED: u32 = 0o400;
const OPEN: u32 = 0o600;

#[cfg(unix)]
fn has(at: &Path, mode: u32) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::symlink_metadata(at).is_ok_and(|of| of.permissions().mode() & 0o7777 == mode)
}

#[cfg(unix)]
fn private_file(at: &Path, contents: &str, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut options = File::options();
    let options = options.write(true).create_new(true).mode(mode);
    options.open(at)?.write_all(contents.as_bytes())
}

/// Elsewhere what is under the user's folder is the user's alone.
#[cfg(not(unix))]
fn has(_: &Path, _: u32) -> bool {
    true
}

#[cfg(not(unix))]
fn private_file(at: &Path, contents: &str, _: u32) -> io::Result<()> {
    fs::write(at, contents)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::testing::Folder;

    #[cfg(unix)]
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

    #[cfg(target_os = "linux")]
    #[test]
    fn settings_a_process_reads_again_are_as_they_were_whatever_is_done_to_them() {
        let at = settings("a.yml", "one: 1").unwrap();
        assert!(fs::write(&at, "one: 2").is_err());
        assert!(fs::rename(&at, "target/moved.yml").is_err());
        assert!(fs::remove_file(&at).is_err());
        // Others have a place of their own, and these keep theirs.
        assert_ne!(settings("a.yml", "one: 3").unwrap(), at);
        assert_eq!(settings("a.yml", "one: 1").unwrap(), at);
        assert_eq!(fs::read_to_string(&at).unwrap(), "one: 1");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_can_be_renewed_by_the_app_and_written_by_nobody() {
        let folder = Folder::new("own-kept", &[("a.js", "old")]);
        for contents in ["old", "new", "newer"] {
            let at = put(&folder, "a.js", contents, LOCKED).unwrap();
            assert_eq!(fs::read_to_string(&at).unwrap(), contents);
            assert!(has(Path::new(&at), LOCKED));
            // The system lets who may do all write all.
            if !rustix::process::geteuid().is_root() {
                assert!(fs::write(&at, "other").is_err());
            }
            let of = fs::metadata(&*folder).unwrap().permissions();
            assert_eq!(of.mode() & 0o777, 0o700);
        }
    }

    /// Where the system has no files that nobody can write in.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn settings_of_one_process_are_not_written_over_for_another() {
        let [one, other] = ["one: 1", "one: 2"].map(|of| settings("b.yml", of).unwrap());
        assert_ne!(one, other);
        assert_eq!(fs::read_to_string(&one).unwrap(), "one: 1");
        assert!(one.ends_with("b.yml"));
    }

    #[test]
    fn a_file_that_many_keep_at_once_is_there_for_all() {
        let folder = Folder::new("own-same", &[("a", "")]);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for turn in 0..60 {
                        put(&folder, &format!("{turn}.js"), "same", LOCKED).unwrap();
                    }
                });
            }
        });
        assert_eq!(fs::read_dir(&*folder).unwrap().count(), 61);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_written_by_many_at_once() {
        let folder = Folder::new("own-many", &[("a", "")]);
        std::thread::scope(|scope| {
            for writer in 0..8 {
                let folder = &folder;
                scope.spawn(move || {
                    for turn in 0..60 {
                        put(folder, "a.js", &format!("{writer} {turn}"), LOCKED).unwrap();
                    }
                });
            }
        });
        assert_eq!(fs::read_dir(&*folder).unwrap().count(), 2);
    }
}
