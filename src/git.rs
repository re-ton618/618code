//! What the app reads of git: which branch a folder is on, by itself; how
//! it differs from its last commit ([`changes`]) or from how it was noted
//! before ([`noted`]), from the program.

mod changes;
mod names;
pub(crate) mod noted;
mod run;

use std::fs;
use std::path::{Path, PathBuf};

pub(crate) use changes::{Changed, Patch, PatchLine, Status, What, ignored, patch, status};
pub(crate) use names::{Touched, names, touched};

use crate::files;

/// The branch that is checked out where `folder` is, or the short name of
/// the commit where none is; empty outside of a repository.
pub(crate) fn branch(folder: &Path) -> String {
    let head = folder
        .ancestors()
        .find_map(|folder| git_folder(&folder.join(".git")))
        .and_then(|git| fs::read_to_string(git.join("HEAD")).ok());
    let Some(head) = head else {
        return String::new();
    };
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_owned(),
        None => head.chars().take(8).collect(),
    }
}

/// The repository that `.git` is or, in a worktree, names.
fn git_folder(git: &Path) -> Option<PathBuf> {
    if git.is_dir() {
        return Some(git.to_owned());
    }
    let named = fs::read_to_string(git).ok()?;
    let named = named.trim().strip_prefix("gitdir: ")?;
    Some(git.parent()?.join(named))
}

/// The folder of the repository that `folder` is a worktree of; none where
/// it is no worktree's.
pub(crate) fn repository(folder: &Path) -> Option<PathBuf> {
    let git = folder.join(".git");
    let named = git_folder(&git).filter(|_| git.is_file())?;
    let worktrees = named.parent()?;
    let repository = worktrees.ends_with(".git/worktrees");
    let repository = repository.then(|| worktrees.ancestors().nth(2))??;
    files::real(repository).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_is_found_from_inside_and_in_a_worktree() {
        let root = std::env::temp_dir().join(format!("618code-git-{}", std::process::id()));
        let git = root.join("app/.git");
        fs::create_dir_all(git.join("worktrees/b")).unwrap();
        fs::create_dir_all(root.join("app/src")).unwrap();
        fs::create_dir_all(root.join("b")).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/fix/login\n").unwrap();
        fs::write(git.join("worktrees/b/HEAD"), "0123456789abcdef\n").unwrap();
        fs::write(root.join("b/.git"), "gitdir: ../app/.git/worktrees/b\n").unwrap();
        let found = ["app", "app/src", "b", ""].map(|folder| branch(&root.join(folder)));
        let app = files::real(&root.join("app")).unwrap();
        let of = ["app", "b", ""].map(|folder| repository(&root.join(folder)));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(found, ["fix/login", "fix/login", "01234567", ""]);
        assert_eq!(of, [None, Some(app), None]);
    }
}
