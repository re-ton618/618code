//! Finds words in what was said in the threads, away from the UI's thread.
//! The agents keep the conversations, each its own in its own way: a
//! [`Keeper`] is what this asks of one, so another agent is one more of
//! those. Nothing of theirs is ever written.
//!
//! A conversation is read once, the first time something is looked for in it,
//! and again after more was said. What is kept of it in memory is only what
//! the user sees of the messages, which is a small part of the files: the rest
//! is what tools printed. So the first search reads files, and the ones after
//! it none.

pub(crate) mod files;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use nsh_core::prelude::SharedString;

use crate::agent::{Millis, ThreadId};
use crate::words::{BORDER, Words, fold};

/// The most messages of a thread that are told, the last ones: the strip in
/// the thread goes through all of them.
const MOST_OF_ONE: usize = 3;
/// The most of all.
const MOST: usize = 60;
/// How much of a line is told before what was found in it, and of the line
/// all in all, in letters: a row has room for no more.
const LINE_BEFORE: usize = 16;
const LINE_LENGTH: usize = 160;

/// What keeps the conversations of an agent.
pub(crate) trait Keeper: Send + Sync {
    /// The files there are, by what the agent knows each conversation by.
    fn files(&self) -> HashMap<String, PathBuf>;

    /// The messages in one of them that the user sees, in their order.
    fn read(&self, file: &Path) -> io::Result<Vec<Said>>;
}

/// A message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Said {
    /// In milliseconds of the system's clock.
    pub(crate) at: Millis,
    /// The user said it.
    pub(crate) users: bool,
    /// Without the marks it was written with, and with a [`BORDER`] between
    /// what is shown apart.
    pub(crate) text: String,
}

/// What is to be found, and where.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Request {
    pub(crate) words: Words,
    /// In the order they are to be looked through.
    pub(crate) places: Vec<Place>,
}

/// A thread, and what its agent knows the conversation by.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    pub(crate) thread: ThreadId,
    pub(crate) session: SharedString,
    /// The commands that went to the model in other words, by when: the user
    /// sees these.
    pub(crate) typed: BTreeMap<Millis, SharedString>,
}

/// A message something was found in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    pub(crate) thread: ThreadId,
    /// Which message of the thread it is, from the first on.
    pub(crate) number: usize,
    pub(crate) at: Millis,
    pub(crate) users: bool,
    /// The line it was found in, or what there is room for of it.
    pub(crate) line: SharedString,
    pub(crate) mark: Range<usize>,
    /// What is there of what is looked for.
    pub(crate) words: SharedString,
    /// All of the message.
    pub(crate) text: Arc<str>,
}

impl Hit {
    /// The same for other words, if the message has those too.
    pub(crate) fn still(self, words: &Words) -> Option<Self> {
        let folded = fold(&self.text);
        let (at, found) = words.fit(&folded)?;
        let (line, mark) = line_of(&self.text, at);
        Some(Self {
            line,
            mark,
            words: found.to_owned().into(),
            ..self
        })
    }
}

/// The conversations that were read.
pub(crate) struct Library {
    keepers: Vec<Box<dyn Keeper>>,
    read: Mutex<HashMap<PathBuf, Conversation>>,
}

struct Conversation {
    /// How the file was as it was read.
    stamp: Stamp,
    messages: Arc<[Message]>,
}

type Stamp = (SystemTime, u64);

struct Message {
    at: Millis,
    users: bool,
    text: Arc<str>,
    folded: String,
}

impl Message {
    fn new(at: Millis, users: bool, text: &str) -> Self {
        Self {
            at,
            users,
            text: text.into(),
            folded: fold(text),
        }
    }
}

impl Library {
    pub(crate) fn new(keepers: Vec<Box<dyn Keeper>>) -> Self {
        Self {
            keepers,
            read: Mutex::default(),
        }
    }

    /// Looks through all that is asked for, and tells what it finds thread by
    /// thread. It ends in the middle once it is `given_up`. The threads it
    /// has no conversation of are given back: no file of theirs is there, or
    /// it cannot be read. `epoch` is when the app started, by the system's
    /// clock as it is set now: what is told is in the time of the app.
    pub(crate) fn look(
        &self,
        request: &Request,
        epoch: Millis,
        given_up: &AtomicBool,
        mut tell: impl FnMut(Vec<Hit>),
    ) -> Vec<ThreadId> {
        let mut missed = Vec::new();
        let files: Vec<_> = self.keepers.iter().map(|keeper| keeper.files()).collect();
        let mut left = MOST;
        for place in &request.places {
            if left == 0 || given_up.load(Ordering::Relaxed) {
                break;
            }
            let of = self.keepers.iter().zip(&files);
            let mut of =
                of.filter_map(|(keeper, files)| Some((keeper, files.get(place.session.as_str())?)));
            let Some((keeper, file)) = of.next() else {
                missed.push(place.thread);
                continue;
            };
            let messages = match self.messages(&**keeper, file) {
                Ok(messages) => messages,
                Err(error) => {
                    log::warn!("618code: {} is not looked through: {error}", place.session);
                    missed.push(place.thread);
                    continue;
                }
            };
            let mut hits = found(&messages, place, epoch, &request.words);
            hits.truncate(left);
            left -= hits.len();
            if !hits.is_empty() {
                tell(hits);
            }
        }
        missed
    }

    /// What was said in the file, which is read if it changed since.
    fn messages(&self, keeper: &dyn Keeper, file: &Path) -> io::Result<Arc<[Message]>> {
        // Another search waits for the file this one reads: it wants it too.
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        let is = fs::metadata(file)?;
        // Taken before it is read: what is added meanwhile is news then.
        let stamp = (is.modified()?, is.len());
        if let Some(known) = read.get(file).filter(|known| known.stamp == stamp) {
            return Ok(known.messages.clone());
        }
        let said = keeper.read(file)?.into_iter();
        let messages: Arc<[Message]> = said
            .map(|said| Message::new(said.at, said.users, &said.text))
            .collect();
        let known = Conversation {
            stamp,
            messages: messages.clone(),
        };
        read.insert(file.to_owned(), known);
        Ok(messages)
    }
}

/// The last messages that have the words, the last one first; before all,
/// those that have them next to one another.
fn found(messages: &[Message], place: &Place, epoch: Millis, words: &Words) -> Vec<Hit> {
    let hit = |(number, message): (usize, &Message)| {
        let its_time = message.at - epoch;
        let typed = place.typed.get(&its_time).filter(|_| message.users);
        let typed = typed.map(|typed| Message::new(message.at, true, typed));
        let message = typed.as_ref().unwrap_or(message);
        let (at, found) = words.fit(&message.folded)?;
        let (line, mark) = line_of(&message.text, at);
        Some(Hit {
            thread: place.thread,
            number,
            at: its_time,
            users: message.users,
            line,
            mark,
            words: found.to_owned().into(),
            text: message.text.clone(),
        })
    };
    let all = messages.iter().enumerate().rev().filter_map(hit);
    let (mut hits, mut apart) = (Vec::new(), Vec::new());
    for hit in all {
        if words.are_all(&hit.words) {
            hits.push(hit);
        } else if apart.len() < MOST_OF_ONE {
            apart.push(hit);
        }
        if hits.len() == MOST_OF_ONE {
            return hits;
        }
    }
    hits.extend(apart);
    hits.truncate(MOST_OF_ONE);
    hits
}

/// The line of `text` that `found` begins in, as far as a row has room for
/// it, and where that is in it.
fn line_of(text: &str, found: Range<usize>) -> (SharedString, Range<usize>) {
    let ends = ['\n', BORDER];
    let start = text[..found.start].rfind(ends).map_or(0, |end| end + 1);
    let end = text[found.start..].find(ends);
    let end = end.map_or(text.len(), |end| found.start + end);
    let start = end - text[start..end].trim_start().len();
    // Far into a line, it begins at a word shortly before.
    let mut before = text[start..found.start].char_indices().rev();
    let from = match before.nth(LINE_BEFORE) {
        Some((far, _)) => {
            let near = &text[start + far..found.start];
            let word = near.find(' ').map_or(0, |space| space + 1);
            start + far + word
        }
        None => start,
    };
    let rest = &text[from..end];
    let cut = rest.char_indices().nth(LINE_LENGTH);
    let to = cut.map_or(end, |(at, _)| from + at);
    let mut line = String::new();
    if from > start {
        line.push('\u{2026}');
    }
    let lead = line.len();
    line.push_str(text[from..to].trim_end());
    if to < end {
        line.push('\u{2026}');
    }
    let mark = lead + found.start - from..lead + found.end.min(to) - from;
    let last = line.len();
    (line.into(), mark.start.min(last)..mark.end.min(last))
}
