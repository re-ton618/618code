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
//!   go on, as Git LFS needs, but without the `lfs.extension.*` of a repository,
//!   which are programs that Git LFS starts;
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
//!
//! What is left: the settings are read a moment before the `git` that is to run
//! without some of them, and that one reads them again. A program that is named
//! in just that moment runs. Git has no way to be kept from a repository's
//! settings, and a copy of all it reads them with (its folder, and that of each
//! repository in it) is more than this is worth.

use std::collections::{BTreeMap, BTreeSet};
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
/// is started in: a hook, say, has them, and whatever it starts. They are those
/// of `git rev-parse --local-env-vars`, and more of the kind.
const ELSEWHERE: [&str; 21] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_REFERENCE_BACKEND",
    "GIT_ATTR_SOURCE",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_SHALLOW_FILE",
    "GIT_GRAFT_FILE",
    // Settings, which would go before those that are given here.
    "GIT_CONFIG_PARAMETERS",
    // The one file that `git config` tells of then, and no other `git` reads.
    "GIT_CONFIG",
    // Paths are given as they are read without these.
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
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
/// writes an index may.
const WITHOUT_FILES: [&str; 5] = [
    "check-attr",
    "check-ignore",
    "config",
    "ls-files",
    "rev-parse",
];
/// What reads files, but none of a repository within the one it works in.
const WITHOUT_REPOSITORIES: [&str; 3] = ["hash-object", "update-index", "write-tree"];
/// Has any other `git` go into none of them either: where the commit of one
/// changed is told all the same.
pub(super) const STAYS_OUT: &str = "--ignore-submodules=dirty";
/// The settings of a filter that name a program, or have git fail without one.
const OF_FILTER: [&str; 4] = [".clean", ".smudge", ".process", ".required"];
/// What an extension of Git LFS is in the place of: what it is given goes on as
/// it is. With nothing there Git LFS fails, and the whole look with it.
const PASSES_ON: &[u8] = b"cat";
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
    /// What is run reads no file of the folder's.
    of_objects: bool,
}

/// What a `git` reads to compare it, and so whose filters it could run.
#[derive(Clone, Copy, PartialEq)]
enum Reads {
    Nothing,
    Files,
    /// Those of the repositories within it, too.
    Repositories,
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

    /// The same for what compares only what is in the repository: two trees,
    /// say. Whoever says so of anything else has a repository's filters run.
    pub(super) fn of_objects(mut self) -> Self {
        self.of_objects = true;
        self
    }

    fn reads<A: AsRef<OsStr>>(&self, args: &[A]) -> Reads {
        // What comes after is a path, and may be called anything.
        let words = args.iter().map(AsRef::as_ref);
        let mut words = words.take_while(|word| *word != "--");
        let stays_out = words.any(|word| word == STAYS_OUT || word == "--ignore-submodules=all");
        // Only options may come before it.
        let mut words = args.iter().map(AsRef::as_ref);
        let does = words.find(|word| !word.as_encoded_bytes().starts_with(b"-"));
        let is = |of: &&str| does.is_some_and(|does| does == *of);
        if self.of_objects || WITHOUT_FILES.iter().any(is) {
            Reads::Nothing
        } else if stays_out || WITHOUT_REPOSITORIES.iter().any(is) {
            Reads::Files
        } else {
            Reads::Repositories
        }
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
    let reads = env.reads(args);
    if reads == Reads::Nothing {
        return Ok(always);
    }
    let ask = |(folder, vars): &(PathBuf, Env), args: &[&str]| {
        let command = command(vars, &always, folder);
        start(patience, command, folder, args, Vec::new(), u64::MAX)
    };
    let mut all = vec![(folder.to_owned(), env.clone())];
    let mut at = 0;
    while reads == Reads::Repositories && at < all.len() {
        for within in repositories(|args| ask(&all[at], args))? {
            // Its settings can say that its files are those of another.
            if all.iter().any(|(folder, _)| *folder == within) {
                return Err("A repository in this folder leads back to one it is in.".into());
            }
            // As git goes into it: not to one around it where it is none.
            let env = Env {
                unfiltered: env.unfiltered,
                ..Env::default().with("GIT_DIR", ".git")
            };
            all.push((within, env));
        }
        at += 1;
    }
    // Only now, as they may change until what is asked for runs.
    let mut programs = BTreeMap::new();
    for of in &all {
        let told = ask(of, &["config", "-z", "--show-scope", "--list"])?;
        if told.code != 0 {
            return Err(told.why());
        }
        blank(&told.written, env.unfiltered, &mut programs);
    }
    Ok(programs.into_iter().chain(always).collect())
}

/// Where the repositories are that a `git` goes into from the one that is
/// asked.
fn repositories(
    ask: impl Fn(&[&str]) -> Result<Output, SharedString>,
) -> Result<Vec<PathBuf>, SharedString> {
    // Not always the folder: `core.worktree` can name any.
    let top = ask(&["rev-parse", "--show-toplevel"])?;
    let written = top.written.strip_suffix(b"\n").unwrap_or(&top.written);
    // Without one git goes nowhere: what is to run says why.
    let Some(top) = path(written).filter(|_| top.code == 0) else {
        return Ok(Vec::new());
    };
    // From there on: a diff of a folder goes through all there is.
    let listed = ask(&["ls-files", "--stage", "--full-name", "-z", ":/"])?;
    if listed.code != 0 {
        return Err(listed.why());
    }
    let entries = listed.written.split(|&byte| byte == 0);
    let entries = entries.filter(|entry| entry.starts_with(REPOSITORY.as_bytes()));
    let within = entries.filter_map(|entry| {
        let at = entry.iter().position(|&byte| byte == b'\t')?;
        path(&entry[at + 1..]).map(|within| top.join(within))
    });
    // One that is not checked out has nothing to be gone into.
    let within: BTreeSet<_> = within.filter(|at| at.join(".git").exists()).collect();
    Ok(within.into_iter().collect())
}

/// Takes in what `git config` told of programs, `all` of which are not to run or
/// those that are the repository's own: these are as the user has them for
/// everywhere, and do nothing where that has none.
fn blank(told: &[u8], all: bool, programs: &mut BTreeMap<OsString, OsString>) {
    let mut pieces = told.split(|&byte| byte == 0);
    let mut users: BTreeMap<&[u8], &[u8]> = BTreeMap::new();
    let mut named: Vec<(&[u8], &[u8])> = Vec::new();
    // The scope, then the name and, on a line after it, what it is.
    while let (Some(scope), Some(set)) = (pieces.next(), pieces.next()) {
        let end = set.iter().position(|&byte| byte == b'\n');
        let (name, value) = end.map_or((set, &b"true"[..]), |end| (&set[..end], &set[end + 1..]));
        let own = matches!(scope, b"local" | b"worktree");
        if !own && !all {
            users.insert(name, value);
            continue;
        }
        let ends = |end: &&str| name.ends_with(end.as_bytes());
        if name.starts_with(b"filter.") && OF_FILTER.iter().any(ends) {
            let required = name.ends_with(b".required");
            named.push((name, if required { b"false" } else { b"" }));
        }
        named.extend(extensions(set).map(|name| (name, PASSES_ON)));
    }
    for (name, nothing) in named {
        let value = users.get(name).copied().unwrap_or(nothing);
        if let (Some(name), Some(value)) = (path(name), path(value)) {
            programs.insert(name.into(), value.into());
        }
    }
}

/// The names of the commands of Git LFS's extensions in a setting. Git LFS takes
/// each line that `git config -l` writes for a setting, and all before its first
/// `=` for the name: any setting can have one in what it is, or in its name.
fn extensions(set: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = set.split(|&byte| byte == b'\n');
    let names = lines.filter_map(|line| line.split(|&byte| byte == b'=').next());
    names.filter(|name| {
        let parts: Vec<_> = name.split(|&byte| byte == b'.').collect();
        matches!(parts[..], [b"lfs", b"extension", _, b"clean" | b"smudge"])
    })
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
