//! Finds programs on this computer, starts them, and ends them with all that
//! they started.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// What the name of a program ends with. The last two are scripts, as npm and
/// many editors put one in the place of a program.
#[cfg(windows)]
const SUFFIXES: [&str; 3] = [".exe", ".cmd", ".bat"];
#[cfg(not(windows))]
const SUFFIXES: [&str; 1] = [""];

/// Where the program called `name` is in the folders of `path`, which is as
/// `PATH` is. A folder told from the current one on is passed over: what is
/// in it is a project's, not the computer's.
pub(crate) fn on_path(path: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .find_map(|folder| at(&folder.join(name)))
}

/// The program that is called so, `named` without what the system has at the
/// end of the name.
pub(crate) fn at(named: &Path) -> Option<PathBuf> {
    let mut all = SUFFIXES.iter().map(|end| {
        // As the system writes it, which the user may see.
        let mut at = named.components().collect::<PathBuf>().into_os_string();
        at.push(end);
        PathBuf::from(at)
    });
    all.find(|at| can_run(at))
}

/// Whether there is a program at `at`.
#[cfg(unix)]
fn can_run(at: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    at.metadata()
        .is_ok_and(|of| of.is_file() && of.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn can_run(at: &Path) -> bool {
    at.is_file()
}

/// What starts the program. On Windows no console opens for it, which one that
/// writes to a terminal would have of its own.
pub(crate) fn command(program: impl AsRef<OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    Command::new(program)
}

/// The same for one that can be ended with all it started ([`end`]).
pub(crate) fn apart(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    // Windows knows of each process which one started it.
    #[cfg(not(unix))]
    let _ = command;
}

/// Kills one that was started [`apart`] and is not waited for yet, with all it
/// started.
pub(crate) fn end(child: &mut Child) -> io::Result<()> {
    #[cfg(unix)]
    {
        let group = rustix::process::Pid::from_child(child);
        rustix::process::kill_process_group(group, rustix::process::Signal::KILL)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default());
        let ended = command(system.join("System32").join("taskkill.exe"))
            .args(["/F", "/T", "/PID", &child.id().to_string()])
            .output();
        // Where that is not to be had at least itself ends.
        match ended {
            Ok(ended) if ended.status.success() => Ok(()),
            _ => child.kill(),
        }
    }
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

#[cfg(test)]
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
        fs::write(first.join("zed.txt"), "").unwrap();
        #[cfg(unix)]
        fs::write(first.join("zed"), "").unwrap();
        for program in ["cursor", "zed"] {
            put(&second, program);
        }
        let path = std::env::join_paths([&first, &second]).unwrap();
        let found = ["cursor", "zed", "code"].map(|name| on_path(&path, name));
        let relative = on_path(OsStr::new(&format!("{near}/second")), "zed");
        fs::remove_dir_all(&root).unwrap();
        let at = |name| Some(second.join(format!("{name}{}", SUFFIXES[0])));
        assert_eq!(found, [at("cursor"), at("zed"), None]);
        assert_eq!(relative, None);
    }

    /// As npm installs one: a script for each shell, and one that Windows runs.
    #[cfg(windows)]
    #[test]
    fn a_script_in_the_place_of_a_program_runs_and_ends_with_what_it_started() {
        let root = crate::testing::Folder::new(
            "programs script",
            &[
                ("omp", "#!/bin/sh\n"),
                ("omp.ps1", ""),
                ("omp.cmd", "@echo %~1\r\n@ping -n 60 127.0.0.1 >nul\r\n"),
            ],
        );
        let found = on_path(root.as_os_str(), "omp").unwrap();
        assert_eq!(found, root.join("omp.cmd"));
        let mut started = command(found);
        started.arg("a b").stdout(std::process::Stdio::piped());
        apart(&mut started);
        let mut child = started.spawn().unwrap();
        let mut says = io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        io::BufRead::read_line(&mut says, &mut line).unwrap();
        assert_eq!(line.trim_end(), "a b");
        end(&mut child).unwrap();
        child.wait().unwrap();
        // What it started has its output too, and would hold it open.
        let began = std::time::Instant::now();
        io::Read::read_to_string(&mut says, &mut line).unwrap();
        assert!(began.elapsed().as_secs() < 20);
    }
}
