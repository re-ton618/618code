//! Runs the `git` program and takes what it writes.
//!
//! # What a repository brings does not run
//!
//! Whoever wrote a repository's settings, or can write a file in it, could name
//! programs there that a `git` starts, and the app looks at folders by itself.
//! So every run goes through [`command`] and [`settings`]. By git's own
//! documentation of its settings (2.56), what names a program and could be come
//! to by what is run here is:
//!
//! - `core.fsmonitor`, hooks (`core.hooksPath`, `hook.*`) and a folder with
//!   settings of its own that is taken for a repository: turned off;
//! - `filter.*`: those of the repository itself are blank, and so are those of
//!   the repositories in it, which a `git` goes into by itself. The user's own
//!   go on, as Git LFS needs;
//! - `diff.external`, `diff.*.command` and `diff.*.textconv`: every diff is
//!   asked for without them ([`super::changes::PLAIN`]);
//! - `core.pager`, `pager.*`: nothing is written to a terminal, and none is
//!   asked for;
//! - `core.sshCommand`, `core.gitProxy`, `core.askPass`, `credential.*.helper`,
//!   `remote.*.vcs`, `remote.*.uploadpack` and addresses that are a command: only
//!   to get what a partial clone lacks, which no run may.
//!
//! No run comes to the others: `alias.*` (none has the name of a command of
//! git's), `core.editor`, `sequence.editor`, `core.alternateRefsCommand`,
//! `gc.recentObjectsHook`, `uploadpack.packObjectsHook`, `gpg.*`, `merge.*.driver`,
//! `mergetool.*`, `difftool.*`, `guitool.*`, `browser.*`, `man.*`, `instaweb.*`,
//! `interactive.diffFilter`, `trailer.*`, `submodule.*.update`, `tar.*.command`,
//! `sendemail.*`, `imap.tunnel`.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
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
const ELSEWHERE: [&str; 11] = [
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
    // Settings, which would go before those that are given here.
    "GIT_CONFIG_PARAMETERS",
];
/// What holds for every run, whatever is set elsewhere.
const ALWAYS: [(&str, &str); 5] = [
    ("core.quotepath", "false"),
    ("core.fsmonitor", "false"),
    ("safe.bareRepository", "explicit"),
    ("core.hooksPath", "/dev/null"),
    // Those that are settings are told by event, and there is only this one that
    // could come: a `git` that commits nothing writes no more than an index.
    ("hook.post-index-change.enabled", "false"),
];
/// What never reads a file to compare it, and so runs no filter. All that
/// writes an index may. Of the others it is found out first which there are.
const WITHOUT_FILTERS: [&str; 5] = [
    "check-attr",
    "check-ignore",
    "config",
    "ls-files",
    "rev-parse",
];
/// The settings of filters that name a program, or have git fail without one.
const FILTERS: &str = r"^filter\..*\.(clean|smudge|process|required)$";
/// The mode of a repository within another, as git has it.
pub(super) const REPOSITORY: &str = "160000";

/// What a `git` finds, besides what the app has.
#[derive(Debug, Clone, Default)]
pub(super) struct Env {
    vars: Vec<(&'static str, OsString)>,
    /// These go before all others.
    settings: Vec<(&'static str, &'static str)>,
    /// No filter runs, not one of the user's own either.
    unfiltered: bool,
}

impl Env {
    /// The same with this variable.
    pub(super) fn with(&self, name: &'static str, value: impl Into<OsString>) -> Self {
        let mut env = self.without(&[name]);
        env.vars.push((name, value.into()));
        env
    }

    pub(super) fn without(&self, names: &[&str]) -> Self {
        let mut env = self.clone();
        env.vars.retain(|(name, _)| !names.contains(name));
        env
    }

    /// The same with this setting.
    pub(super) fn set(mut self, name: &'static str, value: &'static str) -> Self {
        self.settings.push((name, value));
        self
    }

    /// The same, without a filter of the user's either.
    pub(super) fn unfiltered(mut self) -> Self {
        self.unfiltered = true;
        self
    }

    pub(super) fn var(&self, name: &str) -> Option<&OsStr> {
        let mut vars = self.vars.iter();
        vars.find_map(|(of, value)| (*of == name).then_some(&**value))
    }
}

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
    run_for(PATIENCE, &Env::default(), folder, args, input, most)
}

/// The same with this much patience, and with `env`.
pub(super) fn run_for<A: AsRef<OsStr>>(
    patience: Duration,
    env: &Env,
    folder: &Path,
    args: impl IntoIterator<Item = A>,
    input: Vec<u8>,
    most: u64,
) -> Result<Output, SharedString> {
    let args: Vec<A> = args.into_iter().collect();
    let settings = settings(patience, env, folder, &args)?;
    start(
        patience,
        command(env, &settings, folder),
        folder,
        args,
        input,
        most,
    )
}

fn start<A: AsRef<OsStr>>(
    patience: Duration,
    mut command: Command,
    folder: &Path,
    args: impl IntoIterator<Item = A>,
    input: Vec<u8>,
    most: u64,
) -> Result<Output, SharedString> {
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
/// started with, and with these settings before all others.
fn command(env: &Env, settings: &[(OsString, OsString)], folder: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(folder).arg("--no-pager");
    for name in ELSEWHERE {
        command.env_remove(name);
    }
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        // Nor by any way there is, for a git that does not know that.
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("LC_ALL", "C")
        .envs(env.vars.iter().map(|(name, value)| (name, value)));
    let there = std::env::var("GIT_CONFIG_COUNT").ok();
    let there = there.and_then(|count| count.parse().ok());
    command.envs(after(there.unwrap_or(0), settings));
    command
}

/// The variables that have these settings, after as many as the app was started
/// with. Not as arguments: a name may have a `=` in it. A `git` that another
/// starts in a repository within this one has them too.
fn after(there: usize, settings: &[(OsString, OsString)]) -> Vec<(String, OsString)> {
    let count = (there + settings.len()).to_string();
    let mut env = vec![("GIT_CONFIG_COUNT".to_owned(), count.into())];
    for (at, (name, value)) in (there..).zip(settings) {
        env.push((format!("GIT_CONFIG_KEY_{at}"), name.clone()));
        env.push((format!("GIT_CONFIG_VALUE_{at}"), value.clone()));
    }
    env
}

/// What `git args` in `folder` is to run with.
fn settings<A: AsRef<OsStr>>(
    patience: Duration,
    env: &Env,
    folder: &Path,
    args: &[A],
) -> Result<Vec<(OsString, OsString)>, SharedString> {
    let given = |(name, value): &(&str, &str)| (OsString::from(name), OsString::from(value));
    let always: Vec<_> = ALWAYS.iter().chain(&env.settings).map(given).collect();
    // Only options may come before it.
    let mut words = args.iter().map(|arg| arg.as_ref().as_encoded_bytes());
    let does = words.find(|word| !word.starts_with(b"-"));
    let is = |of: &&str| does == Some(of.as_bytes());
    if WITHOUT_FILTERS.iter().any(is) {
        return Ok(always);
    }
    let ask = |folder: &Path, vars: &Env, args: &[&str]| {
        let command = command(vars, &always, folder);
        start(patience, command, folder, args, Vec::new(), u64::MAX)
    };
    let mut filters = BTreeMap::new();
    let mut folders = vec![(folder.to_owned(), env.clone())];
    while let Some((folder, env)) = folders.pop() {
        let args = ["config", "-z", "--show-scope", "--get-regexp", FILTERS];
        let told = ask(&folder, &env, &args)?;
        // It is 1 where there are none.
        if told.code > 1 {
            return Err(told.why());
        }
        blank(&told.written, env.unfiltered, &mut filters);
        // From the root on: a diff of a folder goes through all there is.
        let listed = ask(&folder, &env, &["ls-files", "--stage", "-z", ":/"])?;
        for line in listed.written.split(|&byte| byte == 0) {
            let is = line.starts_with(REPOSITORY.as_bytes());
            let at = line.iter().position(|&byte| byte == b'\t').filter(|_| is);
            let within = at.and_then(|at| path(&line[at + 1..]));
            let within = within.map(|within| folder.join(within));
            // One that is not checked out has nothing to be gone into.
            if let Some(within) = within.filter(|within| within.join(".git").exists()) {
                let env = Env {
                    unfiltered: env.unfiltered,
                    ..Env::default()
                };
                folders.push((within, env));
            }
        }
    }
    Ok(filters.into_iter().chain(always).collect())
}

/// Takes in what `git config` told of filters, `all` of which are not to run or
/// those that are the repository's own: these are as the user has them for
/// everywhere, and blank where that has none.
fn blank(told: &[u8], all: bool, filters: &mut BTreeMap<OsString, OsString>) {
    let mut pieces = told.split(|&byte| byte == 0);
    let mut users: BTreeMap<&[u8], &[u8]> = BTreeMap::new();
    let mut named = Vec::new();
    // The scope, then the name and, on a line after it, what it is.
    while let (Some(scope), Some(set)) = (pieces.next(), pieces.next()) {
        let end = set.iter().position(|&byte| byte == b'\n');
        let (name, value) = end.map_or((set, &b"true"[..]), |end| (&set[..end], &set[end + 1..]));
        let own = matches!(scope, b"local" | b"worktree");
        if !own && !all {
            users.insert(name, value);
        }
        if own || all {
            named.push(name);
        }
    }
    for name in named {
        let none: &[u8] = if name.ends_with(b".required") {
            b"false"
        } else {
            b""
        };
        let value = users.get(name).copied().unwrap_or(none);
        if let (Some(name), Some(value)) = (path(name), path(value)) {
            filters.insert(name.into(), value.into());
        }
    }
}

/// What git wrote, as a path or whatever else the system is given.
pub(super) fn path(written: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    let path = Some(std::os::unix::ffi::OsStrExt::from_bytes(written));
    #[cfg(not(unix))]
    let path = std::str::from_utf8(written).ok().map(OsStr::new);
    path.map(|path: &OsStr| PathBuf::from(path))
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

#[cfg(all(test, unix))]
mod tests;
