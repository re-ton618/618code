//! Finds programs on this computer.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// What the name of a program ends with.
#[cfg(windows)]
const SUFFIXES: [&str; 2] = [".exe", ".cmd"];
#[cfg(not(windows))]
const SUFFIXES: [&str; 1] = [""];

/// Where the program called `name` is in the folders of `path`, which is as
/// `PATH` is. A folder told from the current one on is passed over: what is
/// in it is a project's, not the computer's.
pub(crate) fn on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    let names = SUFFIXES.map(|end| format!("{name}{end}"));
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| names.each_ref().map(|name| folder.join(name)))
        .find(|at| can_run(at))
}

/// Whether there is a program at `at`.
#[cfg(unix)]
pub(crate) fn can_run(at: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    at.metadata()
        .is_ok_and(|of| of.is_file() && of.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub(crate) fn can_run(at: &Path) -> bool {
    at.is_file()
}

/// Puts what can be run as `name` in `folder`.
#[cfg(test)]
pub(crate) fn put(folder: &Path, name: &str) {
    let at = folder.join(format!("{name}{}", SUFFIXES[0]));
    std::fs::write(&at, "").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&at, PermissionsExt::from_mode(0o755)).unwrap();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_program_is_what_can_be_run_in_a_folder_of_the_computer() {
        // Under the folder the tests run in, to be told from there too.
        let near = format!("target/618code-programs-{}", std::process::id());
        let root = std::env::current_dir().unwrap().join(&near);
        let [first, second] = ["first", "second"].map(|folder| root.join(folder));
        // Neither a folder nor a file that is only read is a program.
        fs::create_dir_all(first.join("cursor")).unwrap();
        fs::create_dir_all(&second).unwrap();
        fs::write(first.join("zed"), "").unwrap();
        for program in ["cursor", "zed"] {
            put(&second, program);
        }
        let path = std::env::join_paths([&first, &second]).unwrap();
        let found = ["cursor", "zed", "code"].map(|name| on_path(&path, name));
        let relative = on_path(OsStr::new(&format!("{near}/second")), "zed");
        fs::remove_dir_all(&root).unwrap();
        let at = |name| Some(second.join(name));
        assert_eq!(found, [at("cursor"), at("zed"), None]);
        assert_eq!(relative, None);
    }
}
