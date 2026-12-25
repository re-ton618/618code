//! What of a folder is to be noted: what is not as the index has it that a
//! note begins with, the user's own or that of the note before.
//!
//! What is not copied has a stand-in that differs as it does:
//! - a file larger than [`LARGE`]: by its size and the time of its change;
//! - a repository within this one: its commit or, where something in it is
//!   not committed, one that tells the state of that.
//!
//! What git is told to leave alone is not noted, and a turn may change what
//! that is. What was noted once is followed all the same. What was left out
//! before is no news as it is ignored no more, unless it was written since.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io;
use std::panic::resume_unwind;
use std::path::{Path, PathBuf};
use std::thread::{self, ScopedJoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use nsh_core::prelude::SharedString;

use super::super::run::{Env, Output, REPOSITORY, path};
use super::{
    LARGE, MOST_COPIED, MOST_FILES, OBJECTS, Place, copy_index, done, git, is_gone, unwritten,
};

/// The mode of a file, as git has it.
const FILE: &str = "100644";
/// How many files are copied, in number and in bytes, without a look which of
/// them are committed: that takes longer.
const FEW_FILES: usize = 100;
const FEW_BYTES: u64 = LARGE;
/// The most of what is staged that is copied, in bytes.
const MOST_STAGED: u64 = 32 * 1024 * 1024;

/// A note that another follows, as its place has it.
pub(super) struct Before {
    tree: String,
    pub(super) index: PathBuf,
    /// What was left out of it, a folder with a slash at its end.
    left: HashSet<Vec<u8>>,
    /// The large files.
    large: Vec<Vec<u8>>,
    /// When it was begun.
    at: SystemTime,
}

/// The files of a place that have that.
struct Files {
    index: PathBuf,
    left: PathBuf,
    large: PathBuf,
}

impl Files {
    fn of(place: &Place) -> Self {
        Self {
            index: place.0.join("index"),
            left: place.0.join("left"),
            large: place.0.join("large"),
        }
    }
}

impl Before {
    pub(super) fn read(place: &Place, tree: &str) -> Result<Self, SharedString> {
        let files = Files::of(place);
        let left = fs::read(&files.left).map_err(unwritten)?;
        let large = fs::read(&files.large).map_err(unwritten)?;
        let at = fs::metadata(&files.left).and_then(|of| of.modified());
        Ok(Self {
            tree: tree.to_owned(),
            index: files.index,
            left: pieces(&left).map(<[u8]>::to_owned).collect(),
            large: pieces(&large).map(<[u8]>::to_owned).collect(),
            at: at.map_err(unwritten)?,
        })
    }

    /// Whether what is at `path`, and was last written `at` this time, was
    /// there and left out, and is as it was.
    fn left_out(&self, path: &[u8], at: SystemTime) -> bool {
        let folder = [path, b"/"].concat();
        let folders = (0..path.len()).filter(|&at| path[at] == b'/');
        let mut ways = folders.map(|at| &path[..=at]).chain([path, &folder]);
        at <= self.at && ways.any(|way| self.left.contains(way))
    }
}

/// What in a folder is not as the index has it.
pub(super) struct Differs {
    /// The paths of what is noted as it is, or as gone, each with a zero.
    pub(super) copied: Vec<u8>,
    /// What is as the last commit has it, as `--index-info` takes it: it need
    /// not be copied.
    pub(super) committed: Vec<u8>,
    pub(super) repositories: Vec<StandIn>,
    pub(super) large: Vec<StandIn>,
    /// The paths of what is as the index has it, but not the last commit.
    staged: Vec<Vec<u8>>,
    /// The paths of what is not noted, each with a zero.
    left: Vec<u8>,
    /// When this was begun, by the clock of the disk.
    at: SystemTime,
}

/// What is noted in the place of what is not copied.
pub(super) struct StandIn {
    pub(super) mode: &'static str,
    pub(super) path: Vec<u8>,
    pub(super) tells: Vec<u8>,
}

impl Differs {
    /// `env` has the index the note begins with, and `users` the user's.
    pub(super) fn find(
        folder: &Path,
        top: &Path,
        users: &Env,
        env: &Env,
        before: Option<&Before>,
    ) -> Result<Self, SharedString> {
        let index = env.var("GIT_INDEX_FILE").map(Path::new);
        let begun = index.map(|index| index.with_extension("begun"));
        let begun = begun.ok_or_else(SharedString::default)?;
        let at = File::create(begun).and_then(|file| file.metadata()?.modified());
        // At once: each takes a while in a large folder.
        let (told, forced) = thread::scope(|scope| {
            // Tracked by now, though git leaves it alone.
            let forced = before.map(|before| scope.spawn(|| added(folder, users, &before.tree)));
            let told = status_in(folder, env).and_then(done);
            (told, forced.map(ScopedJoinHandle::join))
        });
        let told = told?.written;
        let forced = forced.map(|forced| forced.unwrap_or_else(|panic| resume_unwind(panic)));
        let forced = forced.transpose()?.unwrap_or_default();
        let mut differs = Self {
            copied: Vec::new(),
            committed: Vec::new(),
            repositories: Vec::new(),
            large: Vec::new(),
            staged: Vec::new(),
            left: Vec::new(),
            at: at.map_err(unwritten)?,
        };
        let mut all = moved(&told);
        if let Some(before) = before {
            let known = all.iter().filter(|one| one.how != How::Left);
            let known: HashSet<&[u8]> = known.map(|one| one.path).collect();
            let more = before
                .large
                .iter()
                .map(|path| &path[..])
                .chain(pieces(&forced));
            let more: HashSet<_> = more.filter(|path| !known.contains(path)).collect();
            all.retain(|one| one.how != How::Left || !more.contains(one.path));
            all.extend(more.into_iter().map(|path| Moved {
                path,
                how: How::Differs,
            }));
        }
        let mut files = Vec::new();
        for one in all {
            let Some(file) = path(one.path).map(|path| top.join(path)) else {
                continue;
            };
            let of = match file.symlink_metadata() {
                Ok(of) => Some(of),
                Err(error) if is_gone(&error) => None,
                // Nor can git read it: it is as the index has it.
                Err(_) => continue,
            };
            let left_out = |at| before.is_some_and(|before| before.left_out(one.path, at));
            let stand_in = |mode, tells| StandIn {
                mode,
                path: one.path.to_owned(),
                tells,
            };
            match (&of, one.how) {
                (_, How::Left) => {
                    differs.left.extend(one.path);
                    differs.left.push(0);
                    continue;
                }
                (_, How::Staged) => {
                    differs.staged.push(one.path.to_owned());
                    continue;
                }
                (Some(of), How::Within) if of.is_dir() => {
                    let (state, at) = state_within(&file, env);
                    if left_out(at.max(written_at(of))) {
                        differs.left.extend(one.path);
                        differs.left.push(0);
                        continue;
                    }
                    if let Some(state) = state {
                        differs.repositories.push(stand_in(REPOSITORY, state));
                        continue;
                    }
                }
                (Some(of), _) if left_out(written_at(of)) => {
                    differs.left.extend(one.path);
                    differs.left.push(0);
                    continue;
                }
                (Some(of), _) if of.is_file() && of.len() > LARGE => {
                    differs.large.push(stand_in(FILE, size_and_time(of)));
                    continue;
                }
                (Some(of), _) if of.is_file() => {
                    if File::open(&file).is_err_and(|error| !is_gone(&error)) {
                        continue;
                    }
                    files.push((one.path, of.len()));
                    continue;
                }
                (Some(of), _) if !of.is_dir() && !of.is_symlink() => continue,
                _ => {}
            }
            differs.copied.extend(one.path);
            differs.copied.push(0);
        }
        let sum = |files: &[(&[u8], u64)]| files.iter().map(|(_, bytes)| bytes).sum::<u64>();
        // What the first note tells of is by the user's index already.
        if before.is_some() && (files.len() > FEW_FILES || sum(&files) > FEW_BYTES) {
            let committed = committed(top, users, &files)?;
            files.retain(|(path, _)| match committed.get(*path) {
                Some(entry) => {
                    differs
                        .committed
                        .extend([entry, &b"\t"[..], path, &[0]].concat());
                    false
                }
                None => true,
            });
        }
        for (path, _) in &files {
            differs.copied.extend(*path);
            differs.copied.push(0);
        }
        let (bytes, files) = (sum(&files), files.len());
        if bytes > MOST_COPIED || files > MOST_FILES {
            let much = bytes as f64 / 1e6;
            let why = format!(
                "{files} files with {much:.0} MB are neither committed nor ignored here, \
                 which is too much to copy at each turn."
            );
            return Err(why.into());
        }
        Ok(differs)
    }

    /// Copies what is staged: the repository forgets it once something else
    /// is. That is not worth a turn, so none is lost for it, and much of it
    /// is left where it is.
    pub(super) fn keep_staged(&self, top: &Path, env: &Env) {
        let mut paths = Vec::new();
        let mut bytes = 0;
        for staged in &self.staged {
            let of = path(staged).and_then(|path| top.join(path).symlink_metadata().ok());
            // They are told a line each.
            if let Some(of) = of.filter(Metadata::is_file)
                && !staged.contains(&b'\n')
            {
                bytes += of.len();
                paths.extend(staged);
                paths.push(b'\n');
            }
        }
        if paths.is_empty() || bytes > MOST_STAGED {
            return;
        }
        let args = ["hash-object", "-w", "--stdin-paths"];
        if let Err(why) = git(env, top, args, paths).and_then(done) {
            log::warn!("618code: what is staged is not copied: {why}");
        }
    }

    /// Keeps what a note that follows this one needs, in the place of what
    /// was kept there before.
    pub(super) fn keep(&self, place: &Place, index: &Path) -> io::Result<()> {
        let files = Files::of(place);
        let write = |to: &Path, bytes: &[u8]| {
            let new = to.with_extension("new");
            fs::write(&new, bytes)?;
            File::options()
                .write(true)
                .open(&new)?
                .set_modified(self.at)?;
            fs::rename(new, to)
        };
        let large = self.large.iter().map(|of| &of.path[..]);
        let large: Vec<u8> = large.flat_map(|path| [path, &[0]].concat()).collect();
        write(&files.large, &large)?;
        write(&files.left, &self.left)?;
        // There is none of a folder with nothing in it.
        if index.exists() {
            let new = files.index.with_extension("new");
            copy_index(index, &new)?;
            fs::rename(new, &files.index)?;
        }
        Ok(())
    }
}

/// What is unmerged, to be taken out of the index, as `--index-info` takes it.
pub(super) fn unmerged(top: &Path, env: &Env) -> Result<Vec<u8>, SharedString> {
    let told = done(git(env, top, ["ls-files", "--unmerged", "-z"], Vec::new())?)?;
    let mut gone = Vec::new();
    for line in pieces(&told.written) {
        // The mode, the name and the stage of each, a tab, and the path.
        let mut parts = line.splitn(2, |&byte| byte == b'\t');
        let name = parts
            .next()
            .and_then(|of| of.split(|&byte| byte == b' ').nth(1));
        if let (Some(name), Some(path)) = (name, parts.next()) {
            let none = vec![b'0'; name.len()];
            gone.extend([b"0 ", &none[..], b"\t", path, &[0]].concat());
        }
    }
    Ok(gone)
}

/// Which of `files` are as the last commit has them, by the user's index: the
/// mode, the object and the stage of each. Not those with a filter, which are
/// noted as they are on the disk.
fn committed(
    top: &Path,
    users: &Env,
    files: &[(&[u8], u64)],
) -> Result<HashMap<Vec<u8>, Vec<u8>>, SharedString> {
    let args = [
        "diff-index",
        "--name-only",
        "--no-renames",
        "--ignore-submodules=all",
        "-z",
        "HEAD",
    ];
    let differ = git(users, top, args, Vec::new())?;
    // There is no commit.
    if differ.code != 0 {
        return Ok(HashMap::new());
    }
    let mut others: HashSet<&[u8]> = pieces(&differ.written).collect();
    let asked = files.iter().flat_map(|(path, _)| [path, &[0][..]].concat());
    let args = ["check-attr", "--stdin", "-z", "filter"];
    let told = done(git(users, top, args, asked.collect())?)?.written;
    // The path, the name of it and what it is, for each.
    let told: Vec<_> = pieces(&told).collect();
    for of in told.as_chunks::<3>().0 {
        let [path, _, is] = of;
        if !matches!(*is, b"unspecified" | b"unset") {
            others.insert(path);
        }
    }
    let asked: HashSet<&[u8]> = files.iter().map(|(path, _)| *path).collect();
    let listed = done(git(users, top, ["ls-files", "--stage", "-z"], Vec::new())?)?;
    let entries = pieces(&listed.written).filter_map(|line| {
        let tab = line.iter().position(|&byte| byte == b'\t')?;
        let (entry, path) = (&line[..tab], &line[tab + 1..]);
        let is = asked.contains(path) && !others.contains(path);
        is.then(|| (path.to_owned(), entry.to_owned()))
    });
    Ok(entries.collect())
}

/// The paths of what the user's index has in `folder`, and `tree` has not.
fn added(folder: &Path, users: &Env, tree: &str) -> Result<Vec<u8>, SharedString> {
    let args = [
        "diff-index",
        "--cached",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        "--ignore-submodules=dirty",
        "-z",
        tree,
        "--",
        ".",
    ];
    Ok(done(git(users, folder, args, Vec::new())?)?.written)
}

/// Something that is not as the index has it, or that the index is not to
/// have.
struct Moved<'a> {
    /// From the root of the repository on.
    path: &'a [u8],
    how: How,
}

#[derive(Clone, Copy, PartialEq)]
enum How {
    Differs,
    /// It is, or is known as, a repository within this one, and more than
    /// its commit may differ.
    Within,
    /// Only the index differs, from the last commit.
    Staged,
    /// Git is told to leave it alone.
    Left,
}

/// What [`status_in`] tells of.
fn moved(told: &[u8]) -> Vec<Moved<'_>> {
    let one = |line| {
        let (kind, rest) = <[u8]>::split_first(line)?;
        let rest = rest.get(1..)?;
        match kind {
            b'!' => {
                return Some(Moved {
                    path: rest,
                    how: How::Left,
                });
            }
            b'?' => {
                let path = rest.strip_suffix(b"/");
                return Some(Moved {
                    path: path.unwrap_or(rest),
                    how: path.map_or(How::Differs, |_| How::Within),
                });
            }
            _ => {}
        }
        // The letters, of the index and of the folder; what of a repository
        // differs; modes and names of objects, one more of each in a merge.
        let fields = match kind {
            b'1' => 8,
            b'u' => 10,
            _ => return None,
        };
        let mut fields = rest.splitn(fields, |&byte| byte == b' ');
        let (letters, within) = (fields.next()?, fields.next()?);
        let path = fields.last()?;
        let how = if letters.get(1) == Some(&b'.') {
            How::Staged
        } else if within.first() == Some(&b'S') && !within.ends_with(b"..") {
            How::Within
        } else {
            How::Differs
        };
        Some(Moved { path, how })
    };
    pieces(told).filter_map(one).collect()
}

fn status_in(folder: &Path, env: &Env) -> Result<Output, SharedString> {
    let args = [
        "status",
        "--porcelain=v2",
        "--branch",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--ignored=matching",
        "--ignore-submodules=none",
        "--",
        ".",
    ];
    git(env, folder, args, Vec::new())
}

/// What stands for the repository in `folder`, where its commit does not
/// tell all of it, and when something in it that is not committed was last
/// written.
fn state_within(folder: &Path, env: &Env) -> (Option<Vec<u8>>, SystemTime) {
    let env = env.without(&["GIT_INDEX_FILE", OBJECTS]);
    let told = match status_in(folder, &env).and_then(done) {
        Ok(told) => told.written,
        Err(why) => return (Some(why.as_bytes().to_owned()), UNIX_EPOCH),
    };
    let mut at = UNIX_EPOCH;
    let mut state = Vec::new();
    let mut clean = true;
    for line in pieces(&told).filter(|line| !line.starts_with(b"!")) {
        clean &= line.starts_with(b"# ") && !line.ends_with(b"(initial)");
        state.extend(line);
        state.push(0);
    }
    for one in moved(&told).iter().filter(|one| one.how != How::Left) {
        let of = path(one.path).map(|path| folder.join(path).symlink_metadata());
        if let Some(Ok(of)) = of {
            at = at.max(written_at(&of));
            state.extend(size_and_time(&of));
        }
    }
    ((!clean).then_some(state), at)
}

/// What stands for a file: no text, so that no lines of it are told of.
fn size_and_time(of: &Metadata) -> Vec<u8> {
    let changed = of.modified().ok();
    let changed = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    let changed = changed.unwrap_or_default().as_nanos();
    format!("\0{} {changed}\n", of.len()).into_bytes()
}

/// When a file was last written, renamed or made, whatever time it was given.
fn written_at(of: &Metadata) -> SystemTime {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let seconds = std::time::Duration::from_secs(of.ctime().unsigned_abs());
        let more = std::time::Duration::from_nanos(of.ctime_nsec().unsigned_abs());
        UNIX_EPOCH + seconds + more
    }
    #[cfg(not(unix))]
    {
        let times = [of.modified(), of.created()];
        times.into_iter().flatten().max().unwrap_or(UNIX_EPOCH)
    }
}

/// What is between the zeros of a list that ends with one.
fn pieces(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    list.split(|&byte| byte == 0)
        .filter(|piece| !piece.is_empty())
}
