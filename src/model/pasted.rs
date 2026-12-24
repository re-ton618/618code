//! Text that was pasted in a message box and is too long to look at there:
//! it is folded. In the box a mark stands in its place ([`marks`]), one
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
        let label = if lines > MOST_LINES {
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
}

/// The numbers in circles, from 1 to 50.
fn marks() -> impl Iterator<Item = char> {
    ('\u{2460}'..='\u{2473}')
        .chain('\u{3251}'..='\u{325f}')
        .chain('\u{32b1}'..='\u{32bf}')
}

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

    /// Writes `other` under what is there, its files with those that are.
    pub(super) fn append(&mut self, other: Self) {
        let mut moved = Vec::new();
        for paste in other.folded() {
            let taken = self.text.contains(paste.mark) || self.paste(paste.mark).is_some();
            let mark = if taken {
                self.free_mark(&other.text)
            } else {
                Some(paste.mark)
            };
            if let Some(mark) = mark {
                let paste = paste.clone();
                self.pastes.push(Paste { mark, ..paste });
            }
            moved.push((paste.mark, mark));
        }
        if !other.text.trim().is_empty() {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(&other.replaced(|paste, to| {
                let mark = moved.iter().find(|(of, _)| *of == paste.mark);
                match mark.and_then(|(_, to)| *to) {
                    Some(mark) => to.push(mark),
                    None => to.push_str(&paste.text),
                }
            }));
        }
        self.files.extend(other.files);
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

    /// A mark that stands for nothing here, nor is in `other`.
    fn free_mark(&self, other: &str) -> Option<char> {
        let is_free = |mark: &char| {
            !self.text.contains(*mark) && !other.contains(*mark) && self.paste(*mark).is_none()
        };
        marks().find(is_free)
    }

    /// Folds what is pasted, if it is long; its mark is yet to be written.
    fn fold(&mut self, pasted: &str) -> Option<char> {
        if pasted.trim().is_empty() || !is_longer(pasted, MOST_LINES, MOST_LETTERS) {
            return None;
        }
        // The same once more, after undo or a removal.
        let text = clean(pasted);
        let again = |paste: &&Paste| *paste.text == text && !self.text.contains(paste.mark);
        if let Some(paste) = self.pastes.iter().find(again) {
            return Some(paste.mark);
        }
        let mark = self.free_mark("")?;
        self.pastes.push(Paste::new(mark, text.into()));
        Some(mark)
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
            Some((units(&draft.text[..at]), draft.paste(mark)?))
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
    /// How much is not shown: "76 more lines".
    pub(crate) more: SharedString,
    pub(crate) ends: SharedString,
    /// All that comes after how it begins.
    pub(crate) rest: SharedString,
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
    // Cut within a line it says so.
    let cut = |at: usize| !rest[..at].ends_with('\n');
    let dots = |cut: bool| if cut { "\u{2026}" } else { "" };
    let begins = format!("{}{}", &said[..head], dots(!rest.starts_with('\n')));
    let ends = format!("{}{}", dots(cut(tail)), &rest[tail..]);
    Some(Shortened {
        begins: begins.into(),
        more: more.into(),
        ends: ends.into(),
        rest: rest.strip_prefix('\n').unwrap_or(rest).to_owned().into(),
    })
}

#[cfg(test)]
mod tests;
