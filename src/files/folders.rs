//! The folders of this computer by a path that is typed, for who has no dialog
//! to choose one in: a phone. A path begins at the root, or that of a drive, or
//! with `~` at the user's own folder.

use std::cmp::Reverse;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf, is_separator};

use crate::git;
use crate::remote::wire::{Folder, Folders};

/// The most that are told: typing finds the others.
const MOST: usize = 50;
#[cfg(not(windows))]
const NO_PATH: &str = "A path begins with / or ~/.";
#[cfg(windows)]
const NO_PATH: &str = "A path begins with a drive, as in C:/, or ~/.";

/// Where the path leads; nowhere, where it begins at neither.
fn at(typed: &str) -> Option<PathBuf> {
    let path = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(is_separator) => {
            let rest = rest.trim_start_matches(is_separator);
            std::env::home_dir()?.join(rest)
        }
        _ => PathBuf::from(typed),
    };
    path.is_absolute().then_some(path)
}

/// The folder at the path, from the root on and as the system's dialog would
/// give it; or why there is none, in a sentence.
pub(crate) fn whole(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    let path = at(typed).ok_or(NO_PATH)?;
    is_folder(&path, typed)?;
    let goes_up = |path: &Path| path.components().any(|part| part == Component::ParentDir);
    // Without what does nothing in it, as a / at its end.
    let path = match goes_up(&path) {
        true => super::real(&path).map_err(|error| error.to_string())?,
        false => path.components().collect(),
    };
    let path = path.into_os_string().into_string();
    path.map_err(|_| format!("The name of {typed} cannot be written here."))
}

fn is_folder(path: &Path, typed: &str) -> Result<(), String> {
    match fs::metadata(path) {
        Ok(of) if of.is_dir() => Ok(()),
        Ok(_) => Err(format!("{typed} is a file and no folder.")),
        Err(error) => Err(no_folder(typed, error.kind())),
    }
}

fn no_folder(typed: &str, why: ErrorKind) -> String {
    match why {
        ErrorKind::PermissionDenied => format!("618code may not look into {typed}."),
        _ => format!("There is no folder {typed} on the computer."),
    }
}

/// The folders in the one that the path leads to so far whose names have what is
/// typed after that: those of git first, then those that begin so. Hidden ones
/// are there once a dot is typed.
pub(crate) fn find(typed: &str) -> Folders {
    let typed = match typed.trim() {
        "~" => "~/",
        typed => typed,
    };
    let folder = whole(typed).ok();
    let name = typed.rfind(is_separator).map_or(0, |at| at + 1);
    let (within, name) = typed.split_at(name);
    let not_there = |why: String| Folders {
        folder: folder.clone(),
        why: Some(why),
        ..Folders::default()
    };
    let Some(path) = at(within) else {
        return not_there(NO_PATH.to_owned());
    };
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(error) => return not_there(no_folder(within, error.kind())),
    };
    let wanted = name.to_lowercase();
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let is_hidden = name.starts_with('.') && !wanted.starts_with('.');
            let lower = name.to_lowercase();
            if is_hidden || !lower.contains(&wanted) {
                return None;
            }
            // Through a link too.
            let path = entry.path();
            path.is_dir().then(|| {
                let is_git = path.join(".git").exists();
                let begins = lower.starts_with(&wanted);
                (Reverse(is_git), Reverse(begins), lower, name, path)
            })
        })
        .collect();
    found.sort_unstable();
    let more = found.len().saturating_sub(MOST) as u32;
    found.truncate(MOST);
    let found = found
        .into_iter()
        .map(|(Reverse(is_git), .., name, path)| Folder {
            name,
            branch: is_git.then(|| git::branch(&path)),
        });
    Folders {
        folder,
        found: found.collect(),
        more,
        why: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn folders_are_found_as_a_path_is_typed_those_of_git_first() {
        let files = [
            ("Work/player/.git/HEAD", "ref: refs/heads/main\n"),
            ("Work/app/a", ""),
            ("Work/my-play/a", ""),
            ("Work/.hidden/a", ""),
            ("Work/plan.md", ""),
        ];
        let root = testing::Folder::new("folders-typed", &files);
        let within = format!("{}/Work", root.display());
        let names = |typed: &str| {
            let found = find(&format!("{within}{typed}")).found.into_iter();
            found.map(|of| of.name).collect::<Vec<_>>()
        };
        assert_eq!(names("/"), ["player", "app", "my-play"]);
        assert_eq!(names("/PL"), ["player", "my-play"]);
        assert_eq!(names("/."), [".hidden"]);
        assert_eq!(names(""), ["Work"]);
        let found = find(&format!("{within}/"));
        assert_eq!(found.folder.map(PathBuf::from), Some(root.join("Work")));
        assert_eq!(found.found[0].branch.as_deref(), Some("main"));
        assert_eq!(found.found[1].branch, None);
        assert_eq!(find(&format!("{within}/pl")).folder, None);

        let up = whole(&format!("{within}/app/../player//")).unwrap();
        assert_eq!(
            Path::new(&up),
            crate::files::real(&root.join("Work/player")).unwrap()
        );
        let why = |typed: String| whole(&typed).unwrap_err();
        assert!(why(format!("{within}/plan.md")).ends_with("is a file and no folder."));
        assert!(why(format!("{within}/none")).starts_with("There is no folder"));
        assert_eq!(why("Work".to_owned()), NO_PATH);
        assert!(find(&format!("{within}/none/")).why.is_some());
    }

    #[test]
    fn a_folder_of_many_tells_the_first_and_how_many_more() {
        let names: Vec<_> = (0..60).map(|at| format!("f{at:02}/a")).collect();
        let files: Vec<_> = names.iter().map(|name| (name.as_str(), "")).collect();
        let root = testing::Folder::new("folders-many", &files);
        let found = find(&format!("{}/", root.display()));
        assert_eq!((found.found.len(), found.more), (MOST, 10));
    }
}
