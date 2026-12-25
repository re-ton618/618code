//! Runs the `git` program and takes what it writes.

use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::thread;
use std::time::Duration;

use nsh_core::prelude::SharedString;

/// How long a `git` may take. One that takes longer waits for something that
/// may never come.
const PATIENCE: Duration = Duration::from_secs(10);
/// What the line that names the problem begins with.
const NAMING: [&str; 2] = ["fatal: ", "error: "];
/// What names a repository, or a part of one, in the place of the one a `git`
/// is started in: a hook, say, has them, and whatever it starts.
const ELSEWHERE: [&str; 10] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_SHALLOW_FILE",
    "GIT_GRAFT_FILE",
];

/// What a `git` finds in its environment.
pub(super) type Env = [(String, OsString)];

/// What a `git` that ended wrote, and how it ended.
pub(super) struct Output {
    pub(super) written: Vec<u8>,
    /// There was more than was wanted.
    pub(super) cut: bool,
    pub(super) code: i32,
    complaint: String,
}

impl Output {
    /// What went wrong, as a sentence.
    pub(super) fn why(&self) -> SharedString {
        if self.complaint.contains("not a git repository") {
            return "This folder is in no git repository.".into();
        }
        let mut lines = self.complaint.lines();
        let named = lines.find_map(|line| {
            let mut naming = NAMING.iter();
            naming.find_map(|start| line.strip_prefix(start))
        });
        match named {
            Some(line) => format!("Git says: {line}").into(),
            None => format!("Git failed with code {}.", self.code).into(),
        }
    }
}

/// Runs `git args` in `folder`, giving it `input`, and waits for it to end,
/// but not for ever ([`PATIENCE`]). Of what it writes, no more than `most`
/// bytes are taken.
///
/// Its words are to be read by a program: paths as they are and in English.
/// It never takes the index's lock from a `git` an agent runs, asks for
/// nothing on a terminal, and gets nothing over the network.
pub(super) fn run<A: AsRef<OsStr>>(
    folder: &Path,
    args: impl IntoIterator<Item = A>,
    input: Vec<u8>,
    most: u64,
) -> Result<Output, SharedString> {
    run_for(PATIENCE, &[], folder, args, input, most)
}

/// The same with this much patience, and with `env` besides what the app has.
pub(super) fn run_for<A: AsRef<OsStr>>(
    patience: Duration,
    env: &Env,
    folder: &Path,
    args: impl IntoIterator<Item = A>,
    input: Vec<u8>,
    most: u64,
) -> Result<Output, SharedString> {
    let mut command = command(env, folder);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: every `git` would flash a console.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| match error.kind() {
        ErrorKind::NotFound if !folder.is_dir() => "This folder is not there.".into(),
        ErrorKind::NotFound => SharedString::from("Git is not installed."),
        _ => format!("Git did not start: {error}.").into(),
    })?;
    // All three pipes at once: one that is full would keep it from ending.
    // On threads that nobody waits for: one that hangs may keep them.
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (tell, told) = channel();
    thread::spawn(move || stdin.map(|mut stdin| stdin.write_all(&input)));
    let complaint = thread::spawn(move || {
        let mut said = Vec::new();
        stderr.map(|mut stderr| stderr.read_to_end(&mut said));
        String::from_utf8_lossy(&said).into_owned()
    });
    thread::spawn(move || {
        let mut written = Vec::new();
        // Dropped with more to come, it ends the program.
        let read = stdout.map(|stdout| {
            let mut wanted = stdout.take(most.saturating_add(1));
            wanted.read_to_end(&mut written)
        });
        let read = read.transpose().map(|_| written);
        drop(tell.send((read, complaint.join().unwrap_or_default())));
    });
    let Ok((written, complaint)) = told.recv_timeout(patience) else {
        end(child);
        return Err("Git did not answer.".into());
    };
    let failed = |error| SharedString::from(format!("Git was cut off: {error}."));
    let mut written = written.map_err(failed)?;
    let cut = written.len() as u64 > most;
    if cut {
        written.pop();
    }
    let status = child.wait().map_err(failed)?;
    Ok(Output {
        written,
        cut,
        code: status.code().unwrap_or(-1),
        complaint,
    })
}

/// A `git` that works in `folder` and nowhere else, whatever the app was
/// started with.
fn command(env: &Env, folder: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(folder)
        .args(["-c", "core.quotepath=false"]);
    for name in ELSEWHERE {
        command.env_remove(name);
    }
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("LC_ALL", "C")
        .envs(env.iter().map(|(name, value)| (name, value)));
    command
}

/// Ends a `git` that hangs, and with it what it waits for: a filter of the
/// user's, say. One that waits for a disk does not even end then, so nobody
/// waits for that.
fn end(mut child: Child) {
    #[cfg(unix)]
    let killed = rustix::process::kill_process_group(
        rustix::process::Pid::from_child(&child),
        rustix::process::Signal::KILL,
    );
    #[cfg(not(unix))]
    let killed = child.kill();
    if let Err(error) = killed {
        log::warn!("618code: a git that hangs is not ended: {error}");
    }
    thread::spawn(move || child.wait());
}

/// All that `git args` writes in `folder`, or why it failed.
pub(super) fn all(folder: &Path, args: &[&str]) -> Result<Vec<u8>, SharedString> {
    let output = run(folder, args, Vec::new(), u64::MAX)?;
    if output.code == 0 {
        Ok(output.written)
    } else {
        Err(output.why())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn a_git_works_where_it_is_started_whatever_the_app_was() {
        let index = [("GIT_INDEX_FILE".to_owned(), OsString::from("mine"))];
        let command = command(&index, Path::new("."));
        let is = |name: &str| {
            let mut all = command.get_envs();
            all.find(|(of, _)| *of == name)
                .unwrap()
                .1
                .map(OsStr::to_owned)
        };
        assert_eq!(is("GIT_DIR"), None);
        assert_eq!(is("GIT_OBJECT_DIRECTORY"), None);
        assert_eq!(is("GIT_INDEX_FILE"), Some("mine".into()));
    }

    #[test]
    fn a_git_that_hangs_is_given_up() {
        let folder = Folder::repository("hangs", &[("a.txt", "a\n")]);
        let began = Instant::now();
        // It hangs in something it started, which has its pipes too.
        let args = ["-c", "alias.hang=!sleep 60", "hang"];
        let patience = Duration::from_millis(200);
        let ran = run_for(patience, &[], &folder, args, Vec::new(), 10);
        assert_eq!(ran.err().unwrap().as_str(), "Git did not answer.");
        assert!(began.elapsed() < Duration::from_secs(30));
    }
}
