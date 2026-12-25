//! The field a message is written in, as the user has it: where the caret
//! is, and what the app writes there itself.
//!
//! What the user edits is told by the field as it goes. What the app adds
//! goes there as an edit too ([`Written`], [`Effect::Write`]): a new value
//! from here would undo a key pressed at the same moment. Only a draft whose
//! field is not on screen is changed here.

use std::collections::BTreeMap;
use std::ops::Range;

use super::{Effect, Millis, Model, Outcome, Reach, ThreadId};

/// A field, in UTF-16 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Field {
    /// What is selected, a caret where that is nothing; none until it was
    /// used.
    pub(crate) selected: Option<(u32, u32)>,
    /// It has the keyboard.
    pub(crate) focused: bool,
    /// An input method composes in it: the keys and the text at the caret
    /// are its own.
    pub(crate) composing: bool,
}

impl Field {
    /// Where the user types; none without the keyboard, and while something
    /// is selected or composed.
    pub(super) fn caret(self) -> Option<u32> {
        let (start, end) = self.selected?;
        (self.focused && !self.composing && start == end).then_some(end)
    }
}

/// Text that goes in a field, and what happens around it; in UTF-16 units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    /// What it takes the place of; none for right at the caret, wherever
    /// that is by then.
    pub(crate) over: Option<Range<u32>>,
    pub(crate) text: String,
    /// Where the caret goes; none for after the text.
    pub(crate) caret: Option<u32>,
    /// The field gets the keyboard.
    pub(crate) takes_keyboard: bool,
}

/// The fields as they were last told of. One that is gone keeps its caret.
#[derive(Debug, Default)]
pub(crate) struct State {
    fields: BTreeMap<ThreadId, Field>,
    /// The thread whose field has the keyboard.
    focused: Option<ThreadId>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Changed(ThreadId, Field),
    /// It is no longer on screen: it has no keyboard, and nothing is
    /// composed in it.
    Gone(ThreadId),
    /// This is to be written for a thread whose field is not on screen.
    Unseen(ThreadId, Written),
    /// This was pasted in it.
    Pasted(ThreadId, String),
    /// The paste that this mark stands for is to be read there again.
    Opened(ThreadId, char),
    /// That paste is not to be sent.
    Removed(ThreadId, char),
    /// An arrow was pressed where it brings back what was sent before
    /// ([`super::recall`]): up for less than 0.
    Recalled(ThreadId, isize),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    match message {
        Message::Changed(thread, field) => {
            let state = &mut model.field;
            let was = state.fields.insert(thread, field).unwrap_or_default();
            if field.focused {
                state.focused = Some(thread);
            } else if state.focused == Some(thread) {
                // Another may have the keyboard by now.
                state.focused = None;
            }
            let mut outcome = model.follow_caret(now);
            // Which keys are bound goes by these; the caret alone is no news.
            if (was.focused, was.composing) != (field.focused, field.composing) {
                outcome.reach = Reach::Model;
            }
            if !field.composing
                && let Some(effects) = model.composed(now, thread)
            {
                outcome.reach = Reach::Model;
                outcome.effects.extend(effects);
            }
            outcome
        }
        Message::Gone(thread) => {
            let field = Field {
                selected: model.field.of(thread).selected,
                ..Field::default()
            };
            update(model, now, Message::Changed(thread, field))
        }
        Message::Unseen(thread, written) => {
            model.write_unseen(thread, written);
            let mut effects = vec![Effect::SaveWork];
            effects.extend(model.draft_changed(now, thread));
            effects.into()
        }
        Message::Pasted(thread, text) => to_write(model.paste(thread, text)),
        Message::Opened(thread, mark) => to_write(model.unfold(thread, mark, true)),
        Message::Removed(thread, mark) => to_write(model.unfold(thread, mark, false)),
        Message::Recalled(thread, by) => to_write(model.recall(thread, by)),
    }
}

/// Nothing shows before it is written.
fn to_write(effects: Vec<Effect>) -> Outcome {
    Outcome {
        reach: Reach::Nothing,
        effects,
    }
}

impl State {
    pub(crate) fn of(&self, thread: ThreadId) -> Field {
        self.fields.get(&thread).copied().unwrap_or_default()
    }

    /// Where the user types, and to which thread.
    pub(super) fn caret(&self) -> Option<(ThreadId, u32)> {
        let thread = self.focused?;
        Some((thread, self.of(thread).caret()?))
    }
}

impl Model {
    /// Changes the draft of a thread whose field is not on screen.
    pub(super) fn write_unseen(&mut self, thread: ThreadId, written: Written) {
        let mut field = self.field.of(thread);
        let Some(desk) = self.desk_mut(thread) else {
            return;
        };
        let mut draft = std::mem::take(&mut desk.draft.text);
        let Written {
            over, text, caret, ..
        } = written;
        let start = match &over {
            Some(over) => over.start,
            None => field.selected.map_or(u32::MAX, |(_, end)| end),
        };
        let end = over.map_or(start, |over| over.end);
        let (from, to) = (byte_at(&draft, start), byte_at(&draft, end));
        draft.replace_range(from..to, &text);
        let after = units(&draft[..from + text.len()]);
        let caret = caret.unwrap_or(after);
        field.selected = Some((caret, caret));
        desk.draft.change(draft);
        if let Some(of) = self.threads.get_mut(&thread) {
            of.draft_changed();
        }
        self.field.fields.insert(thread, field);
    }
}

pub(super) fn units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// The byte of `text` this many UTF-16 units in: the letter's start in the
/// middle of one, and the end past it.
pub(super) fn byte_at(text: &str, at: u32) -> usize {
    let mut units = 0;
    let found = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16() as u32;
        units > at
    });
    found.map_or(text.len(), |(byte, _)| byte)
}
