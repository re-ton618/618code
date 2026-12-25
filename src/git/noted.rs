//! How a folder was at a moment, noted aside so that what changed since can
//! be told, whoever changed it and by whatever means: a turn of an agent is
//! compared by it.
//!
//! What is noted is a tree of git's, of all that is in the folder but what
//! git is told to leave alone: as it is on the disk, whether or not it was
//! committed or added. The user's repository is only read. The tree is made
//! with a copy of its index, and what it needs that the repository does not
//! have is written in a store of the app's own ([`Place`]), which goes on in
//! the repository's. So nothing there changes, no lock is taken that an
//! agent's `git` could find, and to forget a turn is to delete a folder.
//! Nothing of the user's runs either: no hook, and no filter, which may take
//! long and may write (Git LFS does). A file with a filter is noted as it is
//! on the disk, so the first change of one that was as committed has what
//! the filter does in it too.
//!
//! The first note of a turn begins with the user's index, a later one with
//! the index of the note before it. So only what changed since is read and
//! copied, and what the user's `git` is told meanwhile, to add or to ignore
//! a file, does not look like a change of it ([`differs`] has the rest).

mod differs;

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use nsh_core::prelude::SharedString;

use self::differs::{Before, Differs, StandIn};
use super::changes::{PLAIN, Patch, PatchLine, Status, changed, read_patch};
use super::run::{Env, Output, run_for};
use crate::files::MOST_BYTES;

/// How long a `git` may take here: nobody waits for it, and a large folder
/// that was not looked at for long is slow to read.
const PATIENCE: Duration = Duration::from_secs(60);
/// The largest file that is copied, in bytes.
pub(crate) const LARGE: u64 = 8 * 1024 * 1024;
/// The most of what is not committed that is copied, in bytes and in files.
const MOST_COPIED: u64 = 256 * 1024 * 1024;
const MOST_FILES: usize = 20_000;
/// What a look is written in, and what a note needs while it is made: they go
/// with them, and are followed by the process and a number.
const LOOK: &str = "now";
const SCRATCH: &str = "scratch";
/// What a changed line of a repository within this one begins with.
const COMMIT: &str = "Subproject commit ";

/// Counts what is made in a place, for names of its own.
static NUMBER: AtomicU32 = AtomicU32::new(0);

/// A folder of the app's own that has what one or more notes need.
#[derive(Debug, Clone)]
pub(crate) struct Place(PathBuf);

/// A place that goes as this does.
struct Passing(Place);

impl Drop for Passing {
    fn drop(&mut self) {
        self.0.forget();
    }
}

impl Passing {
    /// A new one in `place`, called after `what` it is for.
    fn within(place: &Place, what: &str) -> Result<Self, SharedString> {
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let name = format!("{what}-{}-{number}", std::process::id());
        let place = Place(place.0.join(name));
        fs::create_dir(&place.0).map_err(unwritten)?;
        Ok(Self(place))
    }
}

/// How a folder changed from one note to another, or to how it is now.
pub(crate) struct Between {
    folder: PathBuf,
    from: String,
    to: String,
    env: Vec<(String, OsString)>,
    /// Has what only the second of them needs, if that is of now.
    _now: Option<Passing>,
}

impl Place {
    /// `name`, in the folder where the app keeps them all.
    pub(crate) fn new(within: &Path, name: &str) -> Self {
        Self(within.join(name))
    }

    /// Makes it. What is in it is the user's: nobody else may read it.
    pub(crate) fn make(&self) -> Result<(), SharedString> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(true).create(&self.0).map_err(unwritten)
    }

    /// Deletes it, with all that was noted in it.
    pub(crate) fn forget(&self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != ErrorKind::NotFound
        {
            log::warn!("618code: what was noted of a folder stays: {error}");
        }
    }

    /// Notes how `folder` is now: the name of the note, or why there is none.
    /// `before` is the note here that it follows. It takes some time, and
    /// what changes meanwhile may be in it or not.
    pub(crate) fn note(&self, folder: &Path, before: Option<&str>) -> Result<String, SharedString> {
        let before = before.map(|tree| Before::read(self, tree)).transpose()?;
        let of = Repository::find(folder)?;
        self.open(&[&of.objects])?;
        self.write(folder, &of, before.as_ref(), &self.files(), true)
    }

    /// Notes the same in passing: the place of it, and its name.
    fn look(&self, folder: &Path, before: &str) -> Result<(Passing, String), SharedString> {
        let now = Passing::within(self, LOOK)?;
        let before = Before::read(self, before)?;
        let of = Repository::find(folder)?;
        now.0.open(&[&self.objects()])?;
        // What the turn changed stays for the next look, up to a limit: every
        // state of a file that is seen is one more.
        let mut files = self.files();
        if size_of(&files) > 2 * MOST_COPIED {
            let known = files.into_os_string().into_encoded_bytes();
            files = now.0.files();
            fs::create_dir_all(files.join("info")).map_err(unwritten)?;
            fs::write(files.join("info/alternates"), known).map_err(unwritten)?;
        }
        let tree = now.0.write(folder, &of, Some(&before), &files, false)?;
        Ok((now, tree))
    }

    /// How `folder` changed from the note `from` to `to` or, without one, to
    /// how it is now.
    pub(crate) fn since(
        &self,
        folder: &Path,
        from: &str,
        to: Option<&str>,
    ) -> Result<Between, SharedString> {
        let (objects, to, now) = match to {
            Some(to) => (self.objects(), to.to_owned(), None),
            None => {
                let (now, to) = self.look(folder, from)?;
                (now.0.objects(), to, Some(now))
            }
        };
        Ok(Between {
            folder: folder.to_owned(),
            from: from.to_owned(),
            to,
            env: vec![in_objects(objects)],
            _now: now,
        })
    }

    /// Makes its stores, which go on in `others`.
    fn open(&self, others: &[&Path]) -> Result<(), SharedString> {
        let (files, objects) = (self.files(), self.objects());
        // Not the place itself: one that was forgotten is not to be back.
        for folder in [&files, &objects, &objects.join("info")] {
            match fs::create_dir(folder) {
                Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                    return Err(unwritten(error));
                }
                _ => {}
            }
        }
        let mut lines = Vec::new();
        for other in [&*files].iter().chain(others) {
            lines.extend(other.as_os_str().as_encoded_bytes());
            lines.push(b'\n');
        }
        fs::write(objects.join("info/alternates"), lines).map_err(unwritten)
    }

    /// The trees, and all that is behind them: the files here and the objects
    /// of the repository.
    fn objects(&self) -> PathBuf {
        self.0.join("objects")
    }

    /// The files alone. As git writes one that it finds elsewhere, it makes
    /// that look new: the repository's own would get another time. It still
    /// does so to a folder's tree that the repository has and its index does
    /// not know of, after a stash say: to write all trees here takes too long.
    fn files(&self) -> PathBuf {
        self.0.join("files")
    }

    /// What every `git` that notes something runs with: objects go to this
    /// place, and nothing of the user's is started.
    fn quiet(&self, folder: &Path) -> Result<Vec<(String, OsString)>, SharedString> {
        let asks = r"^filter\..*\.(clean|process|required)$";
        let args = ["config", "-z", "--name-only", "--get-regexp", asks];
        let named = git(&[], folder, args, Vec::new())?;
        let filters = named.written.split(|&byte| byte == 0);
        let filters = filters.filter_map(|name| std::str::from_utf8(name).ok());
        let without = |name: &str| {
            let value = if name.ends_with(".required") {
                "false"
            } else {
                ""
            };
            (name.to_owned(), OsString::from(value))
        };
        let mut settings: Vec<(String, OsString)> = vec![
            // Where there are none. Those that are settings are told by event.
            ("core.hooksPath".to_owned(), self.0.join("hooks").into()),
            ("hook.post-index-change.enabled".to_owned(), "false".into()),
            ("core.fsmonitor".to_owned(), "false".into()),
            // It would be shared by a file in the repository.
            ("core.splitIndex".to_owned(), "false".into()),
            // Refuses files over their line ends.
            ("core.safecrlf".to_owned(), "false".into()),
        ];
        settings.extend(filters.filter(|name| !name.is_empty()).map(without));
        let there = std::env::var("GIT_CONFIG_COUNT").ok();
        let there = there.and_then(|count| count.parse().ok());
        let mut env = after(there.unwrap_or(0), settings);
        env.push(in_objects(self.objects()));
        Ok(env)
    }

    /// Writes a note, with the files in the store `files`. Another that
    /// follows it needs it to be `kept`.
    fn write(
        &self,
        folder: &Path,
        of: &Repository,
        before: Option<&Before>,
        files: &Path,
        kept: bool,
    ) -> Result<String, SharedString> {
        let env = self.quiet(folder)?;
        let write = |files: &Path| self.write_in(folder, of, before, &env, files, kept);
        // Once more, as a file may go, or be cut, as it is read; and where
        // git needs the repository's objects to write the index, as one that
        // is sparse does.
        write(files).or_else(|_| write(&self.objects()))
    }

    fn write_in(
        &self,
        folder: &Path,
        of: &Repository,
        before: Option<&Before>,
        users: &Env,
        files: &Path,
        kept: bool,
    ) -> Result<String, SharedString> {
        let scratch = Passing::within(self, SCRATCH)?;
        let index = scratch.0.0.join("index");
        let first = before.map_or(&of.index, |before| &before.index);
        copy_index(first, &index).map_err(unwritten)?;
        let mut env = users.to_vec();
        env.push(("GIT_INDEX_FILE".to_owned(), index.clone().into()));
        let mut apart = env.clone();
        apart.push(in_objects(files.to_owned()));
        let top = &*of.top;
        let set = |told| {
            let args = ["update-index", "-z", "--add", "--replace", "--index-info"];
            done(git(&apart, top, args, told)?).map(drop)
        };

        let mut differs = Differs::find(folder, top, users, &env, before)?;
        if before.is_none() {
            // What is not in this folder is not told of, but no tree is made
            // while it has a conflict.
            set(differs::unmerged(top, &env)?)?;
            differs.keep_staged(top, &apart);
        }
        set(scratch.0.stand_ins(top, &apart, &differs.repositories)?)?;
        let args = [
            "update-index",
            "-z",
            "--no-split-index",
            "--add",
            "--remove",
            "--replace",
            "--stdin",
        ];
        let copied = std::mem::take(&mut differs.copied);
        done(git(&apart, top, args, copied)?)?;
        if !differs.committed.is_empty() {
            set(std::mem::take(&mut differs.committed))?;
            if kept {
                // So that the note after it need not read them again. It fails
                // where anything else differs, which is no matter here.
                git(&apart, top, ["update-index", "-q", "--refresh"], Vec::new())?;
            }
        }
        if kept {
            differs.keep(self, &index).map_err(unwritten)?;
        }
        // Not in the index that is kept: git would read them to compare.
        set(scratch.0.stand_ins(top, &apart, &differs.large)?)?;
        let tree = done(git(&env, top, ["write-tree"], Vec::new())?)?;
        Ok(String::from_utf8_lossy(&tree.written).trim().to_owned())
    }

    /// Writes the stand-ins, and tells of them as `--index-info` takes it.
    fn stand_ins(&self, top: &Path, env: &Env, all: &[StandIn]) -> Result<Vec<u8>, SharedString> {
        if all.is_empty() {
            return Ok(Vec::new());
        }
        let mut files = Vec::new();
        for (at, stand_in) in all.iter().enumerate() {
            let file = self.0.join(at.to_string());
            fs::write(&file, &stand_in.tells).map_err(unwritten)?;
            files.extend(file.into_os_string().into_encoded_bytes());
            files.push(b'\n');
        }
        let args = ["hash-object", "-w", "--no-filters", "--stdin-paths"];
        let named = done(git(env, top, args, files)?)?;
        let mut told = Vec::new();
        for (stand_in, name) in all.iter().zip(named.written.split(|&byte| byte == b'\n')) {
            told.extend([stand_in.mode.as_bytes(), b" ", name, b"\t"].concat());
            told.extend(&stand_in.path);
            told.push(0);
        }
        Ok(told)
    }
}

impl Between {
    /// Which files changed.
    pub(crate) fn status(&self) -> Result<Status, SharedString> {
        let args = ["diff", &self.from, &self.to, "--raw", "--numstat", "-z"];
        let args = args.iter().chain(&PLAIN);
        let told = done(git(&self.env, &self.folder, args, Vec::new())?)?;
        let mut files = changed(&told.written);
        files.sort_unstable_by(|one, other| one.path.as_str().cmp(&other.path));
        Ok(Status {
            branch: SharedString::default(),
            files,
        })
    }

    /// How the file at `path`, which was at `was`, changed.
    pub(crate) fn patch(&self, path: &str, was: Option<&str>) -> Result<Patch, SharedString> {
        let args = ["--literal-pathspecs", "diff", &self.from, &self.to];
        let args = args.iter().chain(&["--numstat", "--patch"]).chain(&PLAIN);
        let args = args.copied().chain(["--"]).chain(was).chain([path]);
        let (folder, env) = (&self.folder, &self.env);
        read_patch(&run_for(
            PATIENCE,
            env,
            folder,
            args,
            Vec::new(),
            MOST_BYTES,
        )?)
    }
}

impl Patch {
    /// Whether it is of a repository within this one.
    pub(crate) fn is_of_repository(&self) -> bool {
        self.lines
            .iter()
            .any(|line| matches!(line, PatchLine::Code(line) if line.text.starts_with(COMMIT)))
    }
}

/// Deletes what the app keeps in `within` and has no use for any more: what
/// is not among `used`, and older than `age`, as another 618code may have it;
/// and in those that are, what an earlier run was cut off in.
pub(crate) fn tidy(within: &Path, used: &[SharedString], age: Duration) {
    // None was ever made.
    let Ok(all) = fs::read_dir(within) else {
        return;
    };
    for place in all.flatten() {
        let name = place.file_name();
        let is_used = used.iter().any(|used| name == used.as_str());
        let changed = place.metadata().and_then(|of| of.modified());
        let is_old = changed.is_ok_and(|at| at.elapsed().is_ok_and(|since| since >= age));
        if is_used {
            forget_passing(&place.path());
        } else if is_old {
            Place(place.path()).forget();
        }
    }
}

/// Deletes what goes by itself in a place, but for what this run is at.
fn forget_passing(place: &Path) {
    let this = std::process::id().to_string();
    for within in fs::read_dir(place).into_iter().flatten().flatten() {
        let name = within.file_name();
        let mut parts = name.to_str().unwrap_or_default().split('-');
        let passes = matches!(parts.next(), Some(LOOK | SCRATCH));
        if passes && parts.next() != Some(&this) {
            Place(within.path()).forget();
        }
    }
}

/// Where a repository has what is read of it.
struct Repository {
    top: PathBuf,
    index: PathBuf,
    objects: PathBuf,
}

impl Repository {
    fn find(folder: &Path) -> Result<Self, SharedString> {
        let args = [
            "rev-parse",
            "--show-toplevel",
            "--git-path",
            "index",
            "--git-path",
            "objects",
        ];
        let told = done(git(&[], folder, args, Vec::new())?)?;
        let mut lines = told.written.split(|&byte| byte == b'\n');
        let mut next = || Some(folder.join(path(lines.next()?)?));
        let mut found = || {
            Some(Self {
                top: next()?,
                index: next()?,
                objects: next()?,
            })
        };
        found().ok_or_else(|| "The name of this folder cannot be read.".into())
    }
}

/// Copies the index as it is, with when it was written: git reads a file
/// anew that was changed since then. There is none before the first `add`.
fn copy_index(from: &Path, to: &Path) -> io::Result<()> {
    let mut index = match File::open(from) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        index => index?,
    };
    let written = index.metadata()?.modified()?;
    let mut copy = File::create(to)?;
    io::copy(&mut index, &mut copy)?;
    copy.set_modified(written)
}

fn git<A: AsRef<std::ffi::OsStr>>(
    env: &Env,
    folder: &Path,
    args: impl IntoIterator<Item = A>,
    input: Vec<u8>,
) -> Result<Output, SharedString> {
    run_for(PATIENCE, env, folder, args, input, u64::MAX)
}

fn done(output: Output) -> Result<Output, SharedString> {
    if output.code == 0 {
        Ok(output)
    } else {
        Err(output.why())
    }
}

fn in_objects(folder: PathBuf) -> (String, OsString) {
    ("GIT_OBJECT_DIRECTORY".to_owned(), folder.into())
}

/// The settings for a `git`, after as many as the app was started with.
fn after(there: usize, settings: Vec<(String, OsString)>) -> Vec<(String, OsString)> {
    let count = (there + settings.len()).to_string();
    let mut env = vec![("GIT_CONFIG_COUNT".to_owned(), count.into())];
    for (at, (name, value)) in (there..).zip(settings) {
        env.push((format!("GIT_CONFIG_KEY_{at}"), name.into()));
        env.push((format!("GIT_CONFIG_VALUE_{at}"), value));
    }
    env
}

/// How many bytes the objects of a store take.
fn size_of(store: &Path) -> u64 {
    let within = |folder: &Path| fs::read_dir(folder).into_iter().flatten().flatten();
    let objects = within(store).flat_map(|part| within(&part.path()));
    objects
        .filter_map(|of| Some(of.metadata().ok()?.len()))
        .sum()
}

fn is_gone(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn path(written: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    let path = Some(std::os::unix::ffi::OsStrExt::from_bytes(written));
    #[cfg(not(unix))]
    let path = std::str::from_utf8(written).ok().map(std::ffi::OsStr::new);
    path.map(|path: &std::ffi::OsStr| PathBuf::from(path))
}

fn unwritten(error: io::Error) -> SharedString {
    format!("It cannot be noted: {error}.").into()
}

#[cfg(test)]
mod tests;
