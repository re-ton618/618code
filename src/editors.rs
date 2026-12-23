//! The editors on this computer: which there are, and opening something in
//! one. Both wait for the system, so neither is for the UI's thread.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use crate::programs;

/// How long an editor has to fail in: one that goes on past it started.
/// Omarchy's launcher ends before its editor does, and well even where that
/// did not start: of the default editor most failures are not known.
const STARTS_IN: Duration = Duration::from_secs(2);

/// The editors that are looked for, the preferred first: what each is kept
/// as, what it is called, and the programs that start it.
const KNOWN: [(&str, &str, &[&str]); 15] = [
    // Omarchy's own, which starts the one the user chose there.
    ("default", "Default editor", &["omarchy-launch-editor"]),
    ("zed", "Zed", &["zeditor", "zed"]),
    ("vscode", "VS Code", &["code"]),
    ("cursor", "Cursor", &["cursor"]),
    ("vscodium", "VSCodium", &["codium", "vscodium"]),
    ("windsurf", "Windsurf", &["windsurf"]),
    ("sublime", "Sublime Text", &["subl", "sublime_text"]),
    ("idea", "IntelliJ IDEA", &["idea"]),
    ("rustrover", "RustRover", &["rustrover"]),
    ("pycharm", "PyCharm", &["pycharm"]),
    ("webstorm", "WebStorm", &["webstorm"]),
    ("goland", "GoLand", &["goland"]),
    ("clion", "CLion", &["clion"]),
    ("phpstorm", "PhpStorm", &["phpstorm"]),
    ("rider", "Rider", &["rider"]),
];

/// An editor that is there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Editor {
    /// What names it for good.
    pub(crate) slug: &'static str,
    pub(crate) name: &'static str,
    pub(crate) program: PathBuf,
}

/// How the editors are reached: this computer's, or what a test puts in
/// their place.
pub(crate) trait Editors: Send + Sync {
    /// The ones there are, the preferred first.
    fn find(&self) -> Vec<Editor>;

    /// Opens the folder or the file at `path` in `editor`, or tells why it
    /// did not start. It waits for as long as that takes to show.
    fn open(&self, editor: &Editor, path: &str) -> Result<(), String>;
}

/// The ones on this computer.
pub(crate) struct Installed;

impl Editors for Installed {
    fn find(&self) -> Vec<Editor> {
        find_on(&std::env::var_os("PATH").unwrap_or_default())
    }

    fn open(&self, editor: &Editor, path: &str) -> Result<(), String> {
        let path = Path::new(path);
        if !path.exists() {
            return Err(format!("{} is not there.", path.display()));
        }
        let mut command = Command::new(&editor.program);
        command
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // One in a terminal goes by the folder it is started in.
        if path.is_dir() {
            command.current_dir(path);
        }
        // What ends the app from its terminal is not to end the editor.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .spawn()
            .map_err(|error| format!("{} did not start: {error}", editor.name))?;
        let (ends, ended) = channel();
        // Waited for however long it runs: a process nobody waits for stays
        // in the system's list once it ended.
        thread::spawn(move || ends.send(child.wait()));
        match ended.recv_timeout(STARTS_IN) {
            Ok(Ok(status)) if !status.success() => {
                Err(format!("{} did not start: {status}", editor.name))
            }
            _ => Ok(()),
        }
    }
}

/// The editors in the folders of `path`, which is as `PATH` is.
fn find_on(path: &OsStr) -> Vec<Editor> {
    KNOWN
        .iter()
        .filter_map(|&(slug, name, starts_it)| {
            Some(Editor {
                slug,
                name,
                program: starts_it
                    .iter()
                    .find_map(|name| programs::on_path(path, name))?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn the_editors_on_the_path_are_found_the_preferred_first() {
        let root = std::env::temp_dir().join(format!("618code-editors-{}", std::process::id()));
        let [first, second] = ["first", "second"].map(|folder| root.join(folder));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        for program in ["zed", "code", "ls"] {
            programs::put(&first, program);
        }
        for program in ["code", "zeditor", "omarchy-launch-editor"] {
            programs::put(&second, program);
        }
        let path = std::env::join_paths([&first, &root.join("gone"), &second]).unwrap();
        let found = find_on(&path);
        fs::remove_dir_all(&root).unwrap();

        let slugs: Vec<_> = found.iter().map(|editor| editor.slug).collect();
        assert_eq!(slugs, ["default", "zed", "vscode"]);
        // By its own name before one it shares, and the first on the path.
        let folders = found.iter().map(|editor| editor.program.parent().unwrap());
        assert_eq!(folders.collect::<Vec<_>>(), [&second, &second, &first]);
        assert!(find_on(OsStr::new("")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn an_editor_that_does_not_start_is_told_of() {
        let open = |program: &str, path: &str| {
            let editor = Editor {
                slug: "zed",
                name: "Zed",
                program: program.into(),
            };
            Installed.open(&editor, path)
        };
        assert_eq!(open("true", "/"), Ok(()));
        for (program, path) in [
            ("false", "/"),
            ("/no/such/editor", "/"),
            ("true", "/no/such"),
        ] {
            assert!(open(program, path).is_err(), "{program} {path}");
        }
    }
}
