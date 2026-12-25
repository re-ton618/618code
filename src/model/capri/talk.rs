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
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::brief::cut;
use crate::agent::Millis;
use crate::model::clock::moved;

/// How long a talk goes on without a word.
pub(crate) const GOES_ON: Millis = 3 * 60 * 60_000;
/// The most entries that are kept, and the most letters of one.
pub(crate) const KEPT: usize = 400;
const LETTERS: usize = 4_000;
/// How many exchanges of a talk she has in mind, and of the one before.
pub(super) const IN_MIND: usize = 10;
const OF_EARLIER: usize = 3;
/// The entries of an exchange.
const EXCHANGE: usize = 2;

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
    /// Why the question before it got no answer.
    Failed(T),
}

impl<T> Words<T> {
    fn map<U>(&self, of: impl FnOnce(&T) -> U) -> Words<U> {
        match self {
            Self::Asked(words) => Words::Asked(of(words)),
            Self::Said(words) => Words::Said(of(words)),
            Self::Failed(why) => Words::Failed(of(why)),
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
    #[serde(deserialize_with = "readable")]
    entries: Vec<SavedEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SavedEntry {
    /// In milliseconds of the system's clock.
    at: Millis,
    #[serde(flatten)]
    words: Words<String>,
}

/// Those that can be read: one of a kind that this build does not know is
/// not to take the others with it.
fn readable<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<SavedEntry>, D::Error> {
    let entries = Vec::<Value>::deserialize(from)?.into_iter();
    let read = entries.filter_map(|entry| {
        serde_json::from_value(entry)
            .inspect_err(|error| log::warn!("618code: a part of Capri's talk is lost: {error}"))
            .ok()
    });
    Ok(read.collect())
}

fn is_over(last: Millis, now: Millis) -> bool {
    now - last >= GOES_ON
}

impl Talk {
    /// As the last run left it, in one that started at `epoch`.
    pub(crate) fn restored(saved: SavedTalk, epoch: Millis) -> Self {
        let entries = saved.entries.into_iter().map(|of| Entry {
            at: of.at - epoch,
            words: of.words.map(|words| words.clone().into()),
        });
        Self {
            entries: entries.collect(),
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self, epoch: Millis) -> SavedTalk {
        let entries = self.entries.iter().map(|of| SavedEntry {
            at: of.at + epoch,
            words: of.words.map(ToString::to_string),
        });
        SavedTalk {
            entries: entries.collect(),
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

    /// Where the talk begins that ends before `end`.
    fn begins(&self, end: usize) -> usize {
        let pause = self.entries[..end]
            .windows(2)
            .rposition(|two| is_over(two[0].at, two[1].at));
        pause.map_or(0, |last| last + 1)
    }

    /// Where the talk begins that goes on at `now`: past the end where the
    /// last one is over.
    fn goes_on_from(&self, now: Millis) -> usize {
        match self.entries.last() {
            Some(last) if !is_over(last.at, now) => self.begins(self.entries.len()),
            _ => self.entries.len(),
        }
    }

    /// What she has in mind at `now` of the talk that goes on.
    pub(super) fn in_mind(&self, now: Millis) -> &[Entry] {
        last(&self.entries[self.goes_on_from(now)..], IN_MIND)
    }

    /// And of the one before it.
    pub(super) fn earlier(&self, now: Millis) -> &[Entry] {
        let end = self.goes_on_from(now);
        last(&self.entries[self.begins(end)..end], OF_EARLIER)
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
            after_hers: before.is_some_and(|of| matches!(of.words, Words::Said(_))),
        })
    }
}

fn last(entries: &[Entry], exchanges: usize) -> &[Entry] {
    &entries[entries.len().saturating_sub(exchanges * EXCHANGE)..]
}
