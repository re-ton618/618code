//! The names of the files git knows of in a folder, and of those that
//! changed: all of them, however many, so only names. What changed in them
//! is in [`super::changes`].

use std::path::Path;

use nsh_core::prelude::SharedString;

use super::run::{STAYS_OUT, all};

/// What differs from the last commit, by its path from the folder on.
#[derive(Debug, Default)]
pub(crate) struct Touched {
    /// What is there: changed, or new and not ignored.
    pub(crate) changed: Vec<String>,
    /// What is tracked and not there any more.
    pub(crate) gone: Vec<String>,
}

/// What git tracks in `folder`, and what is new and not ignored. A
/// repository within this one ends with a slash.
pub(crate) fn names(folder: &Path) -> Result<Vec<String>, SharedString> {
    let args = [
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "-z",
    ];
    Ok(paths(&all(folder, &args)?).map(str::to_owned).collect())
}

pub(crate) fn touched(folder: &Path) -> Result<Touched, SharedString> {
    // Its paths are from the root of the repository on.
    let from = all(folder, &["rev-parse", "--show-prefix"])?;
    let from = String::from_utf8_lossy(&from);
    let from = from.trim_end_matches(['\n', '\r']);
    let args = [
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        // Of a repository within this one only its commit is of interest.
        STAYS_OUT,
        "--",
        ".",
    ];
    let mut touched = Touched::default();
    for line in paths(&all(folder, &args)?) {
        // Two letters, of the index and of the folder, and a space.
        let Some((letters, path)) = line.split_at_checked(3) else {
            continue;
        };
        let path = path.strip_prefix(from).unwrap_or(path).to_owned();
        // One that was deleted may be there again, or be kept in a merge.
        if letters.contains('D') && folder.join(&path).symlink_metadata().is_err() {
            touched.gone.push(path);
        } else {
            touched.changed.push(path);
        }
    }
    Ok(touched)
}

/// The paths `-z` ends with a zero each. One that is no text cannot be
/// written in a message.
fn paths(written: &[u8]) -> impl Iterator<Item = &str> {
    let pieces = written.split(|&byte| byte == 0);
    pieces
        .filter_map(|path| std::str::from_utf8(path).ok())
        .filter(|path| !path.is_empty())
}
