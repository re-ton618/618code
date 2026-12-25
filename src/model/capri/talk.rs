//! What the user and Capri said to one another: what her tab shows, what is
//! kept for the next run, and of it the part she is given with a question.
//!
//! It is one list. A talk is a stretch of it without [`GOES_ON`] of silence,
//! so whatever is added goes on with the last one or, after hours, begins
//! the next. An entry stands for itself and not for a question with its
//! answer: a question may never get one, and what she says need not be
//! asked for.

use std::ops::Range;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use super::STOPPED;
use super::brief::cut;
use crate::agent::Millis;
use crate::model::clock::moved;
use crate::readable::{List, Readable};

/// How long a talk goes on without a word.
pub(crate) const GOES_ON: Millis = 3 * 60 * 60_000;
/// The most entries that are kept, and the most letters of one.
pub(crate) const KEPT: usize = 400;
const LETTERS: usize = 4_000;
/// How many exchanges of a talk she has in mind, and of the one before.
pub(super) const IN_MIND: usize = 10;
const OF_EARLIER: usize = 3;
/// The most things she said by herself that are given with them.
const BY_HERSELF: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) at: Millis,
    pub(crate) words: Words,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Words<T = SharedString> {
    /// The user's.
    Asked(T),
    /// Hers.
    Said(T),
    /// What she asks of a message that the user wants passed on: to whom, in
    /// what words, or if she shall.
    Checks(T),
    /// Why the question before it got no answer.
    Failed(T),
    /// Why the wish before it came to nothing: the user cut her off before
    /// she knew what it was.
    Dropped(T),
    /// A message of the user's that she passes on `to` a thread.
    Told { to: T, words: T, went: Went<T> },
}

/// Whether it was sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Went<T = SharedString> {
    /// It is once she has said it.
    Soon,
    /// The thread has it, and it is not said there yet.
    Waits,
    Yes,
    /// And why not.
    No(T),
}

impl<T> Words<T> {
    fn map<U>(&self, of: impl Fn(&T) -> U) -> Words<U> {
        match self {
            Self::Asked(words) => Words::Asked(of(words)),
            Self::Said(words) => Words::Said(of(words)),
            Self::Checks(words) => Words::Checks(of(words)),
            Self::Failed(why) => Words::Failed(of(why)),
            Self::Dropped(why) => Words::Dropped(of(why)),
            Self::Told { to, words, went } => Words::Told {
                to: of(to),
                words: of(words),
                went: match went {
                    Went::Soon => Went::Soon,
                    Went::Waits => Went::Waits,
                    Went::Yes => Went::Yes,
                    Went::No(why) => Went::No(of(why)),
                },
            },
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Talk {
    entries: Vec<Entry>,
    /// How many there were before these: the number of an entry stays.
    gone: u32,
    /// The number of the entry at the top of her tab; none while that is at
    /// its end.
    pub(crate) top: Option<u32>,
}

/// An entry as her tab shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Row {
    pub(crate) entry: Entry,
    /// A talk begins with it.
    pub(crate) begins: bool,
    /// It follows something she said.
    pub(crate) after_hers: bool,
}

/// What is kept for the next run.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct SavedTalk {
    entries: List<SavedEntry>,
}

impl Readable for SavedTalk {}

#[derive(Debug, Serialize, Deserialize)]
struct SavedEntry {
    /// In milliseconds of the system's clock.
    at: Millis,
    #[serde(flatten)]
    words: Words<String>,
}

impl Readable for SavedEntry {}

/// Whether she said it.
pub(crate) fn is_hers<T>(words: &Words<T>) -> bool {
    matches!(words, Words::Said(_) | Words::Checks(_))
}

/// Where the talk begins that ends before `end`.
fn begins(entries: &[Entry], end: usize) -> usize {
    let pause = entries[..end]
        .windows(2)
        .rposition(|two| is_over(two[0].at, two[1].at));
    pause.map_or(0, |last| last + 1)
}

/// Where the talk begins that goes on at `now`: past the end where the last
/// one is over.
fn goes_on_from(entries: &[Entry], now: Millis) -> usize {
    match entries.last() {
        Some(last) if !is_over(last.at, now) => begins(entries, entries.len()),
        _ => entries.len(),
    }
}

fn is_over(last: Millis, now: Millis) -> bool {
    now - last >= GOES_ON
}

impl Talk {
    /// As the last run left it, in one that started at `epoch`.
    pub(crate) fn restored(saved: SavedTalk, epoch: Millis) -> Self {
        let entries = saved.entries.read.into_iter().map(|of| Entry {
            at: of.at - epoch,
            words: of.words.map(|words| words.clone().into()),
        });
        let mut entries: Vec<_> = entries.collect();
        for entry in &mut entries {
            if let Words::Told { went, .. } = &mut entry.words
                && matches!(went, Went::Soon | Went::Waits)
            {
                *went = Went::No("The app was closed before it went".into());
            }
        }
        Self {
            entries,
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self, epoch: Millis) -> SavedTalk {
        let entries = self.entries.iter().map(|of| SavedEntry {
            at: of.at + epoch,
            words: of.words.map(ToString::to_string),
        });
        SavedTalk {
            entries: entries.collect::<Vec<_>>().into(),
        }
    }

    pub(super) fn add(&mut self, at: Millis, words: Words) {
        // What the user just asked is to be seen.
        if matches!(words, Words::Asked(_)) {
            self.top = None;
        }
        let words = words.map(|words| cut(words, LETTERS).into_owned().into());
        self.entries.push(Entry { at, words });
        self.drop_first(self.entries.len().saturating_sub(KEPT));
    }

    /// What came of the message she was about to pass on, if there is one;
    /// and the number of its entry.
    pub(super) fn went(&mut self, how: Went) -> Option<u32> {
        let is_soon =
            |of: &Entry| matches!(&of.words, Words::Told { went, .. } if *went == Went::Soon);
        let at = self.entries.iter().rposition(is_soon)?;
        let number = self.gone + at as u32;
        self.came_to(number, how);
        Some(number)
    }

    /// What came of the message of this entry.
    pub(super) fn came_to(&mut self, number: u32, how: Went) {
        let at = number.checked_sub(self.gone);
        let entry = at.and_then(|at| self.entries.get_mut(at as usize));
        if let Some(Words::Told { went, .. }) = entry.map(|entry| &mut entry.words) {
            *went = how;
        }
    }

    /// The system's clock was set `by` this much later
    /// ([`crate::model::clock`]).
    pub(in crate::model) fn clock_set(&mut self, by: Millis) {
        for entry in &mut self.entries {
            entry.at = moved(entry.at, by);
        }
    }

    pub(super) fn forget(&mut self) {
        self.drop_first(self.entries.len());
        self.top = None;
    }

    fn drop_first(&mut self, many: usize) {
        self.entries.drain(..many);
        self.gone += many as u32;
    }

    /// What the user said since `from`, before what they say now.
    pub(super) fn asked_since(&self, from: Millis) -> impl Iterator<Item = (Millis, SharedString)> {
        let late = self.before().iter().filter(move |of| of.at >= from);
        late.filter_map(|of| match &of.words {
            Words::Asked(said) => Some((of.at, said.clone())),
            _ => None,
        })
    }

    /// Whether the last thing before the user spoke now was a message that
    /// they stopped.
    pub(super) fn was_stopped(&self) -> bool {
        let last = self.before().last().map(|entry| &entry.words);
        match last {
            Some(Words::Told { went, .. }) => *went == Went::No(STOPPED.into()),
            Some(Words::Dropped(_)) => true,
            _ => false,
        }
    }

    /// Whether the last thing before the user spoke now was a wish that they
    /// cut her off with, and nothing they are told now has that in it.
    pub(super) fn is_to_hear_of_dropped(&self) -> bool {
        let before = self.before();
        let is_told = |of: &Entry| matches!(of.words, Words::Told { .. });
        matches!(before.last().map(|of| &of.words), Some(Words::Dropped(_)))
            && !self.entries[before.len()..].iter().any(is_told)
    }

    /// What was said before the user asked last: her model has that apart.
    fn before(&self) -> &[Entry] {
        let asked = |of: &Entry| matches!(of.words, Words::Asked(_));
        let last = self.entries.iter().rposition(asked);
        &self.entries[..last.unwrap_or(self.entries.len())]
    }

    /// What she has in mind at `now` of the talk that goes on, and of the one
    /// before it.
    pub(super) fn in_mind(&self, now: Millis) -> (Vec<&Entry>, Vec<&Entry>) {
        let entries = self.before();
        let from = goes_on_from(entries, now);
        let earlier = &entries[begins(entries, from)..from];
        (last(&entries[from..], IN_MIND), last(earlier, OF_EARLIER))
    }

    // What her tab reads.

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The numbers of the entries there are.
    pub(crate) fn numbers(&self) -> Range<u32> {
        self.gone..self.gone + self.entries.len() as u32
    }

    pub(crate) fn row(&self, number: u32) -> Option<Row> {
        let at = number.checked_sub(self.gone)? as usize;
        let entry = self.entries.get(at)?;
        let before = at.checked_sub(1).map(|before| &self.entries[before]);
        Some(Row {
            entry: entry.clone(),
            begins: before.is_none_or(|before| is_over(before.at, entry.at)),
            after_hers: before.is_some_and(|of| is_hers(&of.words)),
        })
    }
}

/// The last exchanges, which begin with what the user asks. What she said by
/// herself in them is no part of one: however much it is, it pushes none out.
fn last(entries: &[Entry], exchanges: usize) -> Vec<&Entry> {
    let asked = |of: &&Entry| matches!(of.words, Words::Asked(_));
    let from = entries
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, of)| asked(of))
        .nth(exchanges - 1)
        .map_or(0, |(at, _)| at);
    // The first thing she says after a question is her answer.
    let mut answers = false;
    let mut all: Vec<_> = Vec::new();
    for entry in &entries[from..] {
        let by_herself = match entry.words {
            Words::Asked(_) => {
                answers = true;
                false
            }
            Words::Said(_) => !std::mem::take(&mut answers),
            Words::Checks(_) => {
                answers = false;
                false
            }
            _ => false,
        };
        all.push((entry, by_herself));
    }
    let count = all.iter().filter(|(_, by_herself)| *by_herself).count();
    let mut too_many = count.saturating_sub(BY_HERSELF);
    all.retain(|(_, by_herself)| {
        let drops = *by_herself && too_many > 0;
        too_many -= usize::from(drops);
        !drops
    });
    all.into_iter().map(|(entry, _)| entry).collect()
}
