//! Text that was pasted in a message box and is too long to look at there:
//! it is folded. In the box a mark stands in its place ([`MARKS`]), one
//! letter, so that the caret, a deletion and undo take it as a whole. What it
//! stands for is told over the box, where it opens again too, and goes to the
//! agent in its place ([`Draft::message`]).
//!
//! A paste stays with its draft while its mark is not in it: undo may bring
//! that back.
//!
//! What was sent has no marks, as the agent keeps it whole. There a long
//! message shows how it begins and ends ([`shortened`]), whoever wrote it.

use std::borrow::Cow;

use nsh_core::prelude::SharedString;

use super::field::{Written, units};
use super::steering::BETWEEN;
use super::thread::Draft;
use super::{Effect, Model, ThreadId};
use crate::format;

/// The most of a paste that is no trouble in the box.
const MOST_LINES: usize = 10;
const MOST_LETTERS: usize = 1_500;
/// The most of a message that shows whole once it is sent, and how much of
/// each end shows of a longer one.
const MOST_SAID_LINES: usize = 16;
const MOST_SAID_LETTERS: usize = 2_000;
const END_LINES: usize = 4;
const END_LETTERS: usize = 400;

/// What stands in a save, before the name of its file, for a text that has one
/// ([`crate::storage`]); and here, where that could not be read. It is a text
/// like any other, so that an earlier build can read the save too, and none that
/// a user writes, by its first letter, which stands for nothing.
pub(crate) const IN_FILE: &str = "\u{f618}long text ";

pub(super) fn is_in_file(text: &str) -> bool {
    text.starts_with(IN_FILE)
}

/// A paste that is folded.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Paste {
    /// What stands for it in the draft.
    pub(crate) mark: char,
    pub(crate) text: SharedString,
    /// "Pasted, 84 lines".
    pub(crate) label: SharedString,
}

impl Paste {
    pub(super) fn new(mark: char, text: SharedString) -> Self {
        let lines = text.lines().count();
        let label = if is_in_file(&text) {
            "Pasted text that could not be read".to_owned()
        } else if lines > MOST_LINES {
            format!("Pasted, {} lines", format::count(lines as u64))
        } else {
            let letters = text.chars().count();
            format!("Pasted, {} characters", format::count(letters as u64))
        };
        Self {
            mark,
            text,
            label: label.into(),
        }
    }

    /// How it begins, or what is to become of it.
    pub(crate) fn begins(&self, most: usize) -> SharedString {
        if is_in_file(&self.text) {
            return "Its file is looked for again as 618code starts.".into();
        }
        format::one_line(&self.text, most).into()
    }
}

/// The numbers in two circles, from 1 to 10: fonts have them, and nobody
/// writes with them. A mark is told from the user's own text by its letter
/// alone, so one that people use, as those in one circle, will not do.
const MARKS: [char; 10] = [
    '\u{24f5}', '\u{24f6}', '\u{24f7}', '\u{24f8}', '\u{24f9}', '\u{24fa}', '\u{24fb}', '\u{24fc}',
    '\u{24fd}', '\u{24fe}',
];

fn is_longer(text: &str, lines: usize, letters: usize) -> bool {
    text.lines().nth(lines).is_some() || text.chars().nth(letters).is_some()
}

/// Text with the line breaks a field has.
pub(super) fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Draft {
    /// The text as the agent is to have it.
    pub(crate) fn whole(&self) -> Cow<'_, str> {
        self.replaced(|paste, to| to.push_str(&paste.text))
    }

    /// The text in short, for who only wants to know which message it is.
    pub(crate) fn in_short(&self) -> Cow<'_, str> {
        self.replaced(|paste, to| {
            to.push('[');
            to.push_str(&paste.label);
            to.push(']');
        })
    }

    /// What goes to the agent. It takes a command for one only without
    /// anything before it.
    pub(super) fn message(&self) -> SharedString {
        let whole = self.whole();
        let begins = whole.trim_start();
        let message = if begins.starts_with('/') {
            begins
        } else {
            &whole
        };
        SharedString::from(message.to_owned())
    }

    /// Whether it begins as a command does, which a paste may do too.
    pub(super) fn begins_with_slash(&self) -> bool {
        let text = self.text.trim_start();
        let first = text.chars().next().and_then(|first| self.paste(first));
        first
            .map_or(text, |paste| paste.text.trim_start())
            .starts_with('/')
    }

    /// The pastes in the text, in its order.
    pub(crate) fn folded(&self) -> Vec<&Paste> {
        let mut folded: Vec<&Paste> = Vec::new();
        if self.pastes.is_empty() {
            return folded;
        }
        for paste in self.text.chars().filter_map(|letter| self.paste(letter)) {
            if !folded.iter().any(|of| of.mark == paste.mark) {
                folded.push(paste);
            }
        }
        folded
    }

    /// Takes the draft to be sent. A paste that is not in its text stays:
    /// its mark may still be on its way to the field.
    pub(super) fn take(&mut self) -> Self {
        let text = &self.text;
        let stays = |paste: &mut Paste| !text.contains(paste.mark);
        let pastes = self.pastes.extract_if(.., stays).collect();
        let left = Self {
            pastes,
            ..Self::default()
        };
        std::mem::replace(self, left)
    }

    /// The drafts under one another, of which `typed` is in the field.
    pub(super) fn join(over: impl IntoIterator<Item = Self>, mut typed: Self) -> Self {
        let aim = typed.aim;
        let last = typed.take();
        let drafts: Vec<_> = over.into_iter().chain([last]).collect();
        // Each has marks of its own, which may be the same.
        let own: String = drafts.iter().map(Self::whole).collect();
        let mut joined = typed;
        joined.aim = aim;
        for draft in drafts {
            let mut marks = Vec::new();
            for paste in draft.folded() {
                marks.push((paste.mark, joined.keep(paste.text.clone(), &own)));
            }
            if !draft.text.trim().is_empty() {
                if !joined.text.is_empty() {
                    joined.text.push_str(BETWEEN);
                }
                joined.text.push_str(&draft.replaced(|paste, to| {
                    let mark = marks.iter().find(|(of, _)| *of == paste.mark);
                    match mark.and_then(|(_, mark)| *mark) {
                        Some(mark) => to.push(mark),
                        None => to.push_str(&paste.text),
                    }
                }));
            }
            joined.files.extend(draft.files);
        }
        joined
    }

    /// Whether all that is in it is there: the agent is to have it whole.
    pub(super) fn is_whole(&self) -> bool {
        !self.folded().iter().any(|paste| is_in_file(&paste.text))
    }

    /// The pastes in the text as they are kept, each with its mark.
    pub(super) fn kept_pastes(&self) -> Vec<(char, String)> {
        let folded = self.folded().into_iter();
        folded
            .map(|paste| (paste.mark, paste.text.to_string()))
            .collect()
    }

    /// Takes the `message` and its `files` out, where it is one of those that
    /// were joined ([`Self::join`]); whether it was there.
    pub(super) fn take_out(&mut self, message: &str, files: &[String]) -> bool {
        let is_there = if message.trim().is_empty() {
            let has = |file: &String| self.files.iter().any(|of| **of == **file);
            files.iter().all(has)
        } else {
            self.take_out_text(message)
        };
        if is_there {
            // One for one: what was typed since may have the same.
            for file in files {
                if let Some(at) = self.files.iter().position(|of| **of == **file) {
                    self.files.remove(at);
                }
            }
        }
        is_there
    }

    /// Its pastes may have other marks here than it was sent with.
    fn take_out_text(&mut self, message: &str) -> bool {
        let text = &self.text;
        // They may lie over one another.
        let after = text
            .char_indices()
            .map(|(at, letter)| at + letter.len_utf8());
        let after = after.filter(|at| text[..*at].ends_with(BETWEEN));
        let starts = [0].into_iter().chain(after);
        let mut found = starts.filter_map(|start| Some((start, self.ends(start, message)?)));
        let Some((start, end)) = found.next() else {
            return false;
        };
        let place = if text[end..].starts_with(BETWEEN) {
            start..end + BETWEEN.len()
        } else {
            start.saturating_sub(BETWEEN.len())..end
        };
        self.text.replace_range(place, "");
        true
    }

    /// Where the `message` ends that begins at `start`, if all of it does and
    /// nothing else.
    fn ends(&self, start: usize, message: &str) -> Option<usize> {
        let typed = &self.text[start..];
        // As it is sent, a command has nothing before it.
        let letters = if message.starts_with('/') {
            typed.trim_start()
        } else {
            typed
        };
        let start = start + typed.len() - letters.len();
        let mut rest = message;
        for (at, letter) in letters.char_indices() {
            if rest.is_empty() && letters[at..].starts_with(BETWEEN) {
                return Some(start + at);
            }
            rest = match self.paste(letter) {
                Some(paste) => rest.strip_prefix(paste.text.as_str())?,
                None => rest.strip_prefix(letter)?,
            };
        }
        rest.is_empty().then_some(self.text.len())
    }

    fn paste(&self, mark: char) -> Option<&Paste> {
        self.pastes.iter().find(|paste| paste.mark == mark)
    }

    /// The text with something in place of each paste.
    fn replaced(&self, put: impl Fn(&Paste, &mut String)) -> Cow<'_, str> {
        if self.pastes.is_empty() {
            return Cow::Borrowed(&self.text);
        }
        let mut whole = String::with_capacity(self.text.len());
        for letter in self.text.chars() {
            match self.paste(letter) {
                Some(paste) => put(paste, &mut whole),
                None => whole.push(letter),
            }
        }
        Cow::Owned(whole)
    }

    /// Keeps a paste under a mark that is in no text here, nor in `other`.
    /// None where all are in use.
    fn keep(&mut self, text: SharedString, other: &str) -> Option<char> {
        let is_free = |draft: &Self, mark: &char| {
            let is_in = |paste: &Paste| paste.mark == *mark || paste.text.contains(*mark);
            !draft.text.contains(*mark)
                && !text.contains(*mark)
                && !other.contains(*mark)
                && !draft.pastes.iter().any(is_in)
        };
        let mut mark = MARKS.into_iter().find(|mark| is_free(self, mark));
        while mark.is_none() {
            // Undo no longer brings back the one that was taken out first.
            let out = |paste: &Paste| !self.text.contains(paste.mark);
            let first = self.pastes.iter().position(out)?;
            self.pastes.remove(first);
            mark = MARKS.into_iter().find(|mark| is_free(self, mark));
        }
        self.pastes.push(Paste::new(mark?, text));
        mark
    }

    /// Folds what is pasted, if it is long; its mark is yet to be written.
    fn fold(&mut self, pasted: &str) -> Option<char> {
        // With a mark in it, it was cut out of the box and goes back.
        let was_here = pasted.chars().any(|letter| self.paste(letter).is_some());
        let is_long = is_longer(pasted, MOST_LINES, MOST_LETTERS);
        if was_here || !is_long || pasted.trim().is_empty() {
            return None;
        }
        // The same once more, after undo or a removal.
        let text = clean(pasted);
        let again = |paste: &&Paste| *paste.text == text && !self.text.contains(paste.mark);
        if let Some(paste) = self.pastes.iter().find(again) {
            return Some(paste.mark);
        }
        self.keep(text.into(), "")
    }
}

impl Model {
    /// Writes what the user pasted at the caret, folded if it is long.
    pub(super) fn paste(&mut self, thread: ThreadId, pasted: String) -> Vec<Effect> {
        let Some(desk) = self.desk_mut(thread) else {
            return Vec::new();
        };
        let mark = desk.draft.fold(&pasted);
        let written = Written {
            over: None,
            text: mark.map_or(pasted, String::from),
            caret: None,
            takes_keyboard: false,
        };
        vec![Effect::Write(thread, written)]
    }

    /// Writes the text of a paste in the place of its mark or, where it is
    /// not wanted, nothing.
    pub(super) fn unfold(&mut self, thread: ThreadId, mark: char, wanted: bool) -> Vec<Effect> {
        let draft = self.desk(thread).map(|desk| &desk.draft);
        let found = draft.and_then(|draft| {
            let at = draft.text.find(mark)?;
            let paste = draft.paste(mark)?;
            let can = !wanted || !is_in_file(&paste.text);
            can.then(|| (units(&draft.text[..at]), paste))
        });
        let Some((at, paste)) = found else {
            return Vec::new();
        };
        let text = if wanted {
            paste.text.to_string()
        } else {
            String::new()
        };
        let written = Written {
            over: Some(at..at + mark.len_utf16() as u32),
            text,
            caret: None,
            takes_keyboard: true,
        };
        vec![Effect::Write(thread, written)]
    }
}

/// A long message that was sent, in short.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Shortened {
    pub(crate) begins: SharedString,
    /// That ends within a line.
    pub(crate) is_cut: bool,
    /// How much is not shown: "76 more lines".
    pub(crate) more: SharedString,
    pub(crate) ends: SharedString,
    /// That begins within a line.
    pub(crate) ends_cut: bool,
    /// All that comes after how it begins.
    pub(crate) rest: SharedString,
    /// How long all of it is, in bytes: the message without the white space
    /// after it.
    pub(crate) length: usize,
}

/// The message in short; none for one that is not long. Its end shows too:
/// what is asked about a paste comes before it or after it.
pub(crate) fn shortened(said: &str) -> Option<Shortened> {
    if !is_longer(said, MOST_SAID_LINES, MOST_SAID_LETTERS) {
        return None;
    }
    let said = said.trim_end();
    let line = said.match_indices('\n').nth(END_LINES - 1);
    let letter = said.char_indices().nth(END_LETTERS);
    let line = line.map_or(said.len(), |(at, _)| at);
    let head = letter.map_or(line, |(at, _)| at.min(line));
    let rest = &said[head..];

    let line = rest.rmatch_indices('\n').nth(END_LINES - 1);
    let letter = rest.char_indices().rev().nth(END_LETTERS - 1);
    let line = line.map_or(0, |(at, _)| at + 1);
    let tail = letter.map_or(line, |(at, _)| at.max(line));

    let hidden = rest[..tail].trim_matches('\n');
    if hidden.is_empty() {
        return None;
    }
    let more = match hidden.lines().count() {
        1 => format!("{} more characters", hidden.chars().count()),
        lines => format!("{lines} more lines"),
    };
    Some(Shortened {
        begins: said[..head].to_owned().into(),
        is_cut: !rest.starts_with('\n'),
        more: more.into(),
        ends: rest[tail..].to_owned().into(),
        ends_cut: !rest[..tail].ends_with('\n'),
        rest: rest.strip_prefix('\n').unwrap_or(rest).to_owned().into(),
        length: said.len(),
    })
}

#[cfg(test)]
mod tests;
