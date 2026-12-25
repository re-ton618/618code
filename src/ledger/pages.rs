//! A file of a conversation as far as it was read: the calls of models in
//! it, and what is known of the conversation. The files grow at their end
//! while they are read, so only whole lines are taken in, and the next time
//! goes on after the last one. A file that is shorter, or not as it was
//! before that place, was written anew and is read from its beginning.

use std::cmp::max_by_key;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use super::readers::Reader;
use super::work::Marks;
use super::{Agent, Closing, Names};
use crate::git;

/// What the files of conversations end with.
const EXTENSION: &str = "jsonl";
/// How much before the place it was read to has to be as it was.
const SEAM: u64 = 64;
/// How far back a call may have been told of before: one that uses several
/// tools at once has their results between its lines.
const REPEATS: usize = 64;

/// A call of a model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Row", into = "Row")]
pub(crate) struct Call {
    /// The same for every copy of it ([`key`]).
    pub(super) key: u64,
    /// When, in milliseconds of the system's clock.
    pub(super) at: i64,
    pub(super) model: u16,
    /// The turn of the file it is of. Which kind of work a turn is, all of
    /// its calls tell.
    pub(super) turn: u32,
    pub(super) marks: Marks,
    /// It is outside the conversation: a title, a summary.
    pub(super) aside: bool,
    pub(super) tokens: Tokens,
    /// What the agent says it cost.
    pub(super) cost: Option<Cost>,
    /// How long it took and how long until its first word, in milliseconds;
    /// zero where it is not told.
    pub(super) took: u32,
    pub(super) first: u32,
    pub(super) tools: Vec<u16>,
}

/// What a call is kept as: its fields without their names.
type Row = (
    u64,
    i64,
    u16,
    u32,
    Marks,
    bool,
    Tokens,
    Option<Cost>,
    u32,
    u32,
    Vec<u16>,
);

impl From<Row> for Call {
    fn from(row: Row) -> Self {
        let (key, at, model, turn, marks, aside, tokens, cost, took, first, tools) = row;
        Self {
            key,
            at,
            model,
            turn,
            marks,
            aside,
            tokens,
            cost,
            took,
            first,
            tools,
        }
    }
}

impl From<Call> for Row {
    fn from(of: Call) -> Self {
        (
            of.key, of.at, of.model, of.turn, of.marks, of.aside, of.tokens, of.cost, of.took,
            of.first, of.tools,
        )
    }
}

/// How many tokens of each kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "[u64; 5]", into = "[u64; 5]")]
pub(crate) struct Tokens {
    /// Read by the model for the first time and not kept.
    pub(crate) input: u64,
    pub(crate) output: u64,
    /// Read again from the provider's cache, and written to it.
    pub(crate) cached: u64,
    pub(crate) caching: u64,
    /// Those of `caching` that are kept for an hour, which cost more.
    pub(crate) for_an_hour: u64,
}

impl From<[u64; 5]> for Tokens {
    fn from([input, output, cached, caching, for_an_hour]: [u64; 5]) -> Self {
        Self {
            input,
            output,
            cached,
            caching,
            for_an_hour,
        }
    }
}

impl From<Tokens> for [u64; 5] {
    fn from(of: Tokens) -> Self {
        [of.input, of.output, of.cached, of.caching, of.for_an_hour]
    }
}

impl Tokens {
    /// All that the model read.
    pub(crate) fn read(self) -> u64 {
        self.input + self.cached + self.caching
    }

    pub(crate) fn all(self) -> u64 {
        self.read() + self.output
    }

    /// Of each kind what `by` makes of both.
    pub(super) fn with(self, other: Self, by: fn(u64, u64) -> u64) -> Self {
        let (mine, other): ([u64; 5], [u64; 5]) = (self.into(), other.into());
        std::array::from_fn(|at| by(mine[at], other[at])).into()
    }
}

/// Billionths of a dollar: sums of them are exact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Cost {
    pub(super) all: u64,
    /// What was paid for what the model read.
    pub(super) read: u64,
}

pub(super) fn billionths(dollars: f64) -> u64 {
    (dollars * 1e9).round() as u64
}

/// What an agent tells of all it used in a conversation until then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Total {
    pub(super) at: i64,
    pub(super) model: u16,
    pub(super) tokens: Tokens,
    pub(super) cost: u64,
}

/// A file of a conversation. A subagent has one of its own.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Page {
    pub(super) agent: Agent,
    /// From the agent's folder on, with `/` between its parts.
    pub(super) path: String,
    /// As it was when it was last read.
    length: u64,
    changed: i64,
    /// How far it was read, and what was before that place.
    read: u64,
    seam: u64,
    /// It is not there any more.
    #[serde(skip)]
    pub(super) gone: bool,
    /// What the agent knows the conversation by, and the one it goes on
    /// with in another file.
    pub(super) session: String,
    pub(super) goes_on_with: Option<String>,
    /// The folder it works in, and that of the repository it is a worktree
    /// of, looked up while it is there: most are gone soon.
    pub(super) folder: String,
    pub(super) repository: String,
    pub(super) title: String,
    /// What it was asked first, for one without a title.
    pub(super) asked: String,
    /// The first time it tells of.
    pub(super) began: i64,
    /// The last one, which a line without a time is of.
    pub(super) latest: i64,
    /// The model it talks with.
    pub(super) model: Option<u16>,
    turn: u32,
    pub(super) calls: Vec<Call>,
    /// Each one that told of more than the one before.
    pub(super) totals: Vec<Total>,
    /// It has something that was not kept.
    #[serde(skip)]
    pub(super) unkept: bool,
    /// It was read by another version, so its file is read anew. The app may
    /// have closed before that.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) old: bool,
}

impl Page {
    pub(super) fn place(&self) -> (Agent, String) {
        (self.agent, self.path.clone())
    }

    /// The place of the conversation this one is a part of: a subagent's file
    /// is in the folder beside its thread's that is called like it.
    pub(super) fn whole(&self) -> (Agent, String) {
        let (agent, path) = self.place();
        let mut parts = path.splitn(3, '/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(bucket), Some(session), Some(_)) => {
                (agent, format!("{bucket}/{session}.{EXTENSION}"))
            }
            _ => (agent, path),
        }
    }

    pub(super) fn is_part(&self) -> bool {
        self.whole() != self.place()
    }

    /// Notes when something was. The first line that has a time is the
    /// file's first.
    pub(super) fn heard(&mut self, at: i64) {
        if self.began == 0 {
            self.began = at;
        }
        self.latest = self.latest.max(at);
    }

    /// A call of the conversation, which `ends` its turn or goes on with
    /// tools. One that was told of just before is told of once more.
    pub(super) fn add(&mut self, mut call: Call, ends: bool) {
        self.heard(call.at);
        let known = self.calls.iter().rev().take(REPEATS);
        let turn = match known.into_iter().position(|known| known.key == call.key) {
            Some(back) => {
                let at = self.calls.len() - 1 - back;
                let known = &mut self.calls[at];
                known.tokens = known.tokens.with(call.tokens, u64::max);
                known.cost = max_by_key(known.cost, call.cost, |cost| cost.map(|cost| cost.all));
                known.marks |= call.marks;
                known.tools.append(&mut call.tools);
                known.turn
            }
            None => {
                call.turn = self.turn;
                self.calls.push(call);
                self.turn
            }
        };
        if ends && turn == self.turn {
            self.turn += 1;
        }
    }

    /// A call outside the conversation.
    pub(super) fn add_aside(&mut self, call: Call) {
        self.heard(call.at);
        self.calls.push(Call {
            aside: true,
            ..call
        });
    }

    /// The agent told that it had used all this by now.
    pub(super) fn add_total(&mut self, total: Total) {
        let last = self.totals.iter().rfind(|of| of.model == total.model);
        if last.is_none_or(|last| (last.tokens, last.cost) != (total.tokens, total.cost)) {
            self.totals.push(total);
        }
    }

    /// Reads what is new in `file` of `folder`, and tells how much that was.
    /// As the app closes, the rest is left for the next time.
    pub(super) fn read_on(
        &mut self,
        folder: &Path,
        file: &Found,
        reader: &dyn Reader,
        names: &mut Names,
        closing: &Closing,
    ) -> u64 {
        if self.old {
            *self = Self::default();
        }
        if self.has(file) {
            return 0;
        }
        self.agent = reader.agent();
        self.path.clone_from(&file.path);
        // One that cannot be read now is tried again the next time.
        let at = folder.join(&file.path);
        match self.read_lines(&at, file.length, reader, names, closing) {
            Ok(read) => {
                if !closing.has_begun() {
                    (self.length, self.changed) = (file.length, file.changed);
                }
                if self.repository.is_empty()
                    && !self.folder.is_empty()
                    && let Some(of) = git::repository(Path::new(&self.folder))
                {
                    self.repository = of.to_string_lossy().into_owned();
                }
                self.unkept |= read > 0;
                read
            }
            Err(error) => {
                log::debug!("618code: the usage in {} is not read: {error}", file.path);
                0
            }
        }
    }

    /// Whether it is read as far as `file` went.
    pub(super) fn has(&self, file: &Found) -> bool {
        (self.length, self.changed) == (file.length, file.changed)
    }

    fn read_lines(
        &mut self,
        at: &Path,
        length: u64,
        reader: &dyn Reader,
        names: &mut Names,
        closing: &Closing,
    ) -> io::Result<u64> {
        let mut file = File::open(at)?;
        if self.read == 0 || (length >= self.read && seam(&mut file, self.read)? == self.seam) {
            return self.take_in(file, reader, names, closing);
        }
        let before = std::mem::take(self);
        self.agent = before.agent;
        self.path.clone_from(&before.path);
        let read = self.take_in(file, reader, names, closing);
        // What was lost is known only once all of it is read.
        if closing.has_begun() {
            *self = before;
            return Ok(0);
        }
        self.keep_lost(before);
        read
    }

    /// Reads from where it was read to, to the last whole line, or to the
    /// one it is at as the app closes.
    fn take_in(
        &mut self,
        file: File,
        reader: &dyn Reader,
        names: &mut Names,
        closing: &Closing,
    ) -> io::Result<u64> {
        let mut lines = BufReader::with_capacity(256 * 1024, file);
        let mut line = Vec::new();
        if self.read > 0 && reader.rewrites_first_line() {
            lines.seek(SeekFrom::Start(0))?;
            lines.read_until(b'\n', &mut line)?;
            reader.read(&line, self, names);
        }
        lines.seek(SeekFrom::Start(self.read))?;
        let from = self.read;
        while !closing.has_begun() {
            line.clear();
            let read = lines.read_until(b'\n', &mut line)?;
            // The last one is still being written, or there is none.
            if line.last() != Some(&b'\n') {
                break;
            }
            self.read += read as u64;
            if !reader.passes_over(&line) {
                reader.read(&line, self, names);
            }
        }
        self.seam = seam(&mut lines.into_inner(), self.read)?;
        Ok(self.read - from)
    }

    /// Keeps the calls that were in the file before it was written anew and
    /// are not any more, and what they are of where it does not say.
    fn keep_lost(&mut self, before: Self) {
        if self.session.is_empty() {
            self.session = before.session;
            self.folder = before.folder;
            self.repository = before.repository;
            self.title = before.title;
            self.asked = before.asked;
            self.began = before.began;
        }
        let known: HashSet<u64> = self.calls.iter().map(|call| call.key).collect();
        let last = self.totals.last().map_or(0, |total| total.at);
        let lost = before.totals.into_iter().filter(|total| total.at > last);
        self.totals.extend(lost);
        let first = self.turn + 1;
        for mut call in before.calls {
            if !known.contains(&call.key) {
                call.turn += first;
                self.turn = self.turn.max(call.turn + 1);
                self.calls.push(call);
            }
        }
    }
}

/// What is just before `at`: it tells whether the file is as it was.
fn seam(file: &mut File, at: u64) -> io::Result<u64> {
    let from = at.saturating_sub(SEAM);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(at - from).read_to_end(&mut bytes)?;
    Ok(hash([bytes.as_slice()]))
}

/// What a call is known by in every file it is in: what the provider named
/// its answer, where that can be no other's, and else the place it has in
/// the conversation, which goes with it as that is copied.
pub(super) fn key(answer: Option<&str>, entry: &str, at: i64) -> u64 {
    /// Some servers on the user's own computer give every answer one name,
    /// a short one.
    const NAME: usize = 16;
    match answer.filter(|name| name.len() >= NAME) {
        Some(name) => hash([name.as_bytes()]),
        None => hash([entry.as_bytes(), &at.to_le_bytes()]),
    }
}

/// FNV-1a: it is kept between runs, so it has to stay the same, which the
/// standard library does not promise of its own.
fn hash<const PARTS: usize>(parts: [&[u8]; PARTS]) -> u64 {
    let bytes = parts.into_iter().flatten();
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A file of a conversation that is there.
pub(super) struct Found {
    pub(super) path: String,
    length: u64,
    changed: i64,
}

/// The files of conversations in `folder` and in the folders in it, or some
/// of them as the app closes.
pub(super) fn find(folder: &Path, closing: &Closing) -> Vec<Found> {
    let mut found = Vec::new();
    look_in(folder, "", closing, &mut found);
    found
}

fn look_in(folder: &Path, path: &str, closing: &Closing, found: &mut Vec<Found>) {
    // One that is not there has nothing.
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if closing.has_begun() {
            return;
        }
        let name = entry.file_name();
        let (Some(name), Ok(kind)) = (name.to_str(), entry.file_type()) else {
            continue;
        };
        let path = if path.is_empty() {
            name.to_owned()
        } else {
            format!("{path}/{name}")
        };
        if kind.is_dir() {
            look_in(&entry.path(), &path, closing, found);
        } else if kind.is_file()
            && Path::new(name)
                .extension()
                .is_some_and(|is| is == EXTENSION)
            && let Ok(about) = entry.metadata()
        {
            let changed = about.modified().ok();
            let changed = changed.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
            found.push(Found {
                path,
                length: about.len(),
                changed: changed.map_or(0, |since| since.as_nanos() as i64),
            });
        }
    }
}
